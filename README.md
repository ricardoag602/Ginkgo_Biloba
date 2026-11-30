# Ginkgo Biloba Rust workspace

This workspace starts a reusable 2D engine for music-driven games and a separate game crate for **Ginkgo Biloba**.

| Crate | First capabilities |
| --- | --- |
| `engine-core` | Fixed-step simulation timing with bounded catch-up, plus timestamped logical button transitions. |
| `engine-2d` | 2D transforms, camera projection, hitboxes, swept collision checks, and PNG textures. |
| `engine-audio` | Native PCM output, WAV sound effects, and an audible playback estimate from device timestamps. |
| `engine-rhythm` | Audio frame conversion, beat phase, and configurable timing windows. |
| `engine-scene` | Versioned JSON rooms, sparse terrain grids, object hierarchies, typed components, and validated saves. |
| `engine-script` | External Rhai behaviors and typed property overrides per scene object. |
| `ginkgo-game` | A headless comparison of baseline shots and shots that can interrupt a cypress tank on the beat. |
| `rhythm-test` | A native 120 BPM click track, visual pulse, and keyboard timing test. |
| `scene-viewer` | A native scene editor with a hierarchy, inspector, and game camera preview. |

The headless game trial uses local Cargo dependencies. The native test uses CPAL for audio, winit for window and keyboard events, and softbuffer for drawing. The first native build may need to fetch these dependencies.

## Run the mechanics trial

Run both commands from this folder with Rust 1.85 or newer and a linker for your platform. Build the native test once or run `cargo fetch --locked` to cache dependencies for offline workspace tests.

```text
cargo test --workspace --locked --offline
cargo run -p ginkgo-game --locked --offline
```

The trial sends a synthetic press and release through the input queue, checks the shot path, and applies the same timing to both versions of the cypress encounter. The rhythm mode can interrupt an active windup on a well-timed hit. The console output includes the timing error, hit, and interrupt for each trial.

## Try the native rhythm test

```text
cargo run -p rhythm-test --locked
```

The window plays a four-beat click loop on the default output device. Its four markers follow the same beat grid used to grade taps. Start at low volume and tap along for a few bars to see the signed timing error.

| Control | Action |
| --- | --- |
| Space | Tap once and see the grade and milliseconds early or late. |
| Left / Right | Narrow or widen the Perfect window by 5 ms. |
| Down / Up | Narrow or widen the On Beat window by 5 ms. |
| R | Restart from the first bar or retry the default audio device. |
| Esc | Close the test. |

The windows start at ±40 ms for Perfect and ±100 ms for On Beat. Changes apply to the next tap. Compare wired and wireless output on the same machine to check whether the reported offsets shift.

## Walk through the first scene

Open the swamp room JSON in VS Code, then run the walkthrough from the workspace root.

```text
cargo test -p engine-scene --test swamp_walkthrough --locked --offline -- --nocapture
```

The walkthrough loads the room, finds the cypress by its ID, moves it from `[3.0, 0.0]` to `[5.0, 2.0]`, and saves a temporary copy. It reopens the copy and checks the new position, parent, and 350 ms windup. In VS Code, set a breakpoint on the `Scene::load` line of the walkthrough and choose **Debug** above `move_cypress_and_reopen`. Use **F10** to follow each step. [Swamp room](scenes/swamp-test.scene.json) · [Walkthrough test](crates/engine-scene/tests/swamp_walkthrough.rs)

Each object has an ID, display name, optional parent ID, and a transform relative to its parent. A root object's transform is relative to the room origin. Keep the ID when renaming an object so existing parent links still resolve. The default transform is position `[0, 0]`, rotation `0` degrees, and scale `[1, 1]`.

Add new properties under an object's `components` map, with names such as `ginkgo.lily_pad` or `engine.camera_2d`. The scene loader preserves component data it has never seen. When a system uses a component, it can read it into a Rust type with `object.component::<YourType>(key)`. Reserve a new `format_version` for incompatible changes to the shared scene structure and add a migration or reader for it.

## Edit the swamp room

```text
cargo run -p scene-viewer --locked --offline
```

The editor remembers the active scene when you open a room from **Project** or save it. On a fresh workspace, it opens the [Swamp Test Room](scenes/swamp-test.scene.json). The hierarchy displays parent and child objects, and the inspector shows the selected object's properties. In the swamp room, try this first.

1. Click the green cypress in the viewport. Check that **Cypress Tank** is highlighted in the hierarchy. Click its hierarchy row to select the same object from there.
2. Click **Position X**, type `5`, and press **Enter**. The cypress moves in the viewport. Click **Undo** to move it back, then **Redo** to restore the edit.
3. Click **Windup (ms)**, type `500`, and press **Enter**. The inspector now shows 500 ms.
4. Click **Save Copy**, then press **R**. The editor makes the copy active and reopens it from disk. Both edits should still be visible when you select the cypress.

**Save** writes to the active scene file. **Save Copy** makes a fresh file beside it and makes that copy active. Close the editor and run the same launch command to continue in the active scene.

| Control | Action |
| --- | --- |
| Left click | Select a shape or hierarchy row, or focus an inspector field. |
| + Object | Create and select a starter rectangle at the center of the Scene camera. |
| Click the object's name or F2 | Rename the selected object. Press Enter to apply. |
| Right drag | Pan the Scene camera. |
| Mouse wheel | Zoom Scene view around the cursor. |
| Scene / Game or Tab | Switch between Scene view and the first usable camera defined in the room. |
| Play / Stop or F5 | Start a fresh playtest from the scene currently in the editor, or return to editing. |
| WASD | Move Player Spawn during Play using its attached script. |
| Double-tap W | Dash toward the cursor in the Game viewport. With the cursor outside the viewport, dash up. |
| Left click in Play | Aim and slash. A click during a dash queues the slash for the end of the dash. |
| Home | Reset the Scene camera. |
| Enter | Apply the value in the focused field. |
| Ctrl+Z | Undo the last committed edit, or cancel a focused field edit. |
| Redo, Ctrl+Y, or Ctrl+Shift+Z | Reapply the next undone edit. |
| Save or Ctrl+S | Save the active scene. |
| Save Copy or Ctrl+Shift+S | Save a new copy and make it active. |
| R | Reopen the active scene from disk. |
| Esc | Stop Play, cancel a focused edit, or close the editor. |

To start with a different room, pass its path after `--`. Shapes use the `engine.shape_2d` component for kind, size, and RGB color. They inherit parent transforms. Viewport clicks select the frontmost shape where shapes overlap.

Committing a new change after undoing clears the redo history. Reopening a scene starts a fresh edit history.

The hierarchy, inspector, and viewport are independent panels. Each reads from the same editor state, and edits go through the [editor actions](crates/scene-viewer/src/editor.rs). The default theme and panel dimensions live in [UI settings](crates/scene-viewer/src/view/ui.rs). The startup code supplies the cypress windup as a field definition, so the inspector can draw and edit that value through its generic number field. [Field definitions](crates/scene-viewer/src/main.rs)

### Build another room in Project

1. In the **Project** dock below the viewport, open **Scenes** and click **+ Scene**. Type a room name such as `Tide Pool` and press **Enter**. The editor creates `scenes/tide-pool.scene.json` with a Game Camera and opens it. Use **+ Object** and **Save** to start laying out the room.
2. Click another scene in the list to switch rooms. If the current room has edits, choose **Save**, **Discard**, or **Cancel**. Each opened room starts with a fresh undo history.
3. To attach a behavior, select an object, open **Project → Scripts**, select a `.rhai` file, and click **Attach**. Edit the resulting attachment in the Inspector. In **Assets**, select a PNG to see its preview or select a PNG or WAV to read its project-relative path in the status bar.

The dock includes matching files in subfolders of `scenes/`, `scripts/`, `assets/`, and `prefabs/`. Click **Refresh** after adding files on disk. Click **Project** to collapse the dock. Play uses the full viewport and restores the dock when you stop.

### Reuse objects with prefabs

1. Select an object in the Hierarchy. Open **Project → Prefabs**, click **+ Prefab**, and name the asset. This saves the selected object and its descendants as a `.prefab.json` file. The selected object's local rotation and scale carry over. Each placement sets its new position.
2. In any room, select a prefab and click **Place**. Move the cursor in Scene view to see the placement outline. Click once per copy, hold **Shift** to snap to the room's one-unit grid, and press **Esc** when finished.
3. Try the bundled **Cypress Tank** in Mire Crossing. Each placement includes its own **Slam Hitbox**. Click **Play** to test it. The regular **Undo**, **Redo**, and **Save** actions cover the whole placed hierarchy.

Placed copies are independent scene objects. Edit a copy's name, components, or script settings to make a variant, then save it as a new prefab to reuse it. Keep referenced script and asset files with the project. A prefab carries its used render layers between rooms. The editor reuses layers by display name and creates missing ones. The prefab file API remaps declared object-ID fields, including the cypress's attack hitbox link. Capture the object that owns both ends of those links.

### Paint terrain

Open **Mire Crossing** from **Project → Scenes**, or launch it directly.

```powershell
cargo run -p scene-viewer --locked --offline -- scenes/mire-crossing.scene.json
```

1. Click **Terrain** or press **B**. Choose a swatch on the right and drag in the viewport. The brush fills gaps between mouse events, and one drag is one undoable edit.
2. Use **Eraser** to remove tiles. Right-drag pans the camera, and the mouse wheel zooms. **Esc** cancels a stroke while it is still in progress or exits Terrain when the brush is idle.
3. Press **F5**. In Mire Crossing, hold **W** from the spawn to reach the basalt barrier. Restart Play and hold **D** to follow the trail across the river to the cypress. Tiles marked **Solid** stop both walking and dashes. **Save** keeps the room's terrain.

Tiles are one world unit on each side and render behind the object layers. The scene stores its palette and occupied cells under `terrain`. A palette entry has a name, RGB color, and optional `solid` flag. The file's `cells` map is keyed by Y first, then X, and stores zero-based palette indices. Leave existing indices in place when adding swatches to a saved room.

### Customize tiles in the Tilemap Editor

1. Press **F4**, or click **Terrain → Edit Tiles**, to open the Tilemap Editor. Select an existing tile, use **+ Tile** to start a blank one, or **Copy** to make a variant.
2. Edit the tile's name and base color. Enter any RGB hex value, such as `#345680`. **Base Off** lets the sprite's transparent pixels show what's underneath. **Solid** makes that tile block movement everywhere it is painted.
3. Put a PNG or sprite sheet in `assets/`, then click **Choose PNG**. The picker also accepts a project-relative location through **Path**. Drag across the image in **Sheet** to pick a region, or enter its pixel position and size as `x, y, width, height`. **Use Whole PNG** clears the crop. **Clear** removes the image.
4. Set the sprite tint, flip either axis, or click the angle to rotate by 90 degrees. **Preview** shows a repeated patch of the tile, including transparency. Use **Back to Map** or **F4** to return and paint with that tile.

Changing a tile updates every painted cell that uses it. **Delete** asks for confirmation and clears those cells. **Undo** restores the tile and its cells. **Save** writes the palette, sprite paths and regions, and the painted grid to the room. Keep referenced PNGs with the project. If a PNG is changed on disk, use **Refresh** in the picker to reload its preview.

### Set an object's render layer

Select an object with a shape. Open **Render Layer** at the top of the Inspector and choose a layer. The change applies in Scene, Game, and Play views. Use the Hierarchy to select an object covered by something in front of it.

Choose **+ New Layer** from the same menu, type a name, and press **Enter**. The new layer goes just in front of the selected object's current layer, or just in front of Gameplay when there is no selected object. Open the menu again to assign it to an object. Layers are listed from back to front, and the mouse wheel scrolls longer lists. Creating and renaming objects, adding layers, and changing assignments all support **Undo** and **Redo**.

Objects without a layer are in **Gameplay**. The swamp's **North Wall** is an example of a Background object. To set the order within a layer in a scene file, add `"engine.render_layer_2d": { "layer": "foreground", "order": 4 }` under `components`. Higher values draw in front, and ties follow file order. In Play, an attached script's numeric `layer` adds to that within-layer order. Render layers are assigned per object and control visual stacking and viewport picking. Parent transforms and gameplay collision are independent of them.

### Link rooms with doorways

Start **Play** in **Swamp Test Room** and hold **A** to walk west into the doorway. You'll arrive on the east side of **Mire Crossing**. Walk east with **D** from that arrival point to return. The doorway outlines and arrival diamonds are guides in Scene view. A doorway fires when the player's hitbox enters its passable box during Play.

1. In the destination room, open **Project → Scenes → Doorways** or press **F6**. Choose **+ Arrival**, name the marker, set its position, and **Save**.
2. Open the source room. Use **+ Door** in the same panel. Set the position and hitbox dimensions, choose the destination room, and select the arrival marker. If the destination has a Player Spawn, you can select it instead.
3. **Save** the link and press **F5** to try it. To make a return route, author another doorway facing the other direction. Undo and redo cover object creation and doorway links.

Play carries the player's current and maximum health across rooms and keeps the audio stream running. A marker in a room without a Player Spawn brings the current player hierarchy with it. An arrival inside a doorway can leave and re-enter to trigger it. Other rooms load their saved layouts. Returning to the starting room uses the editor snapshot from when you pressed Play. **Stop** returns to the original editing session.

## Play the swamp room

1. Select **Player Spawn** and change its **Position X** in the inspector. Leave the change unsaved and click **Play**.
2. Hold **WASD** to move the teal diamond. The viewport uses the room's **Game Camera**. Release the keys to stop moving.
3. Click **Stop**, then **Play** again. The diamond starts at the edited position. Stop and use **Undo** to undo your inspector edit.
4. To try a different speed, stop Play, select **Player Spawn**, and open **Scripts → move_2d.rhai** in the Inspector. Set `move_speed` to `10` and press **Enter**. Start Play again to try it. **Reset** restores the script's default speed of `4`.

Play sends direction to the object marked `ginkgo.player_spawn`. The [play session](crates/ginkgo-game/src/play.rs) runs attached scripts at a fixed simulation step. Each **Play** starts from the current scene, and **Stop** discards the live changes.

### Test solid walls

1. In the Swamp Test Room, start **Play** and hold **W** until you reach the north wall. Hold **W+D** to slide along it. Point the cursor beyond the wall and double-tap **W** to try dashing through it.
2. Stop Play and select an object. Close **Scripts** in the Inspector if it is open. Click **+ Hitbox**, then **Solid** next to **Hitbox Width**. Edit **Hitbox Width** and **Hitbox Height** to size the blocker, then save the scene.

Solid boxes block scripted objects that have their own hitbox. The box dimensions and the object's transform determine its world-space bounds. **Slam Hitbox** is passable and checks for damage when the attack lands.

### Test the cypress slam

1. Click **Play** and hold **D** until the cypress's gold attack outline appears. Release **D** and stay there. When the outline flashes red, the health bar drops from 100 to 80.
2. Stop and start again. This time, press **A** as soon as the gold outline appears. If the player's hitbox clears the attack area before impact, health stays at 100. The cypress can attack again after its recovery.
3. Stop and select **Slam Hitbox** just below **Cypress Tank** in the **Hierarchy**. Its outline appears in Scene view. Change **Position X**, **Position Y**, **Hitbox Width**, or **Hitbox Height** in the **Inspector**. Select **Player Spawn** to see and resize the player's hitbox.

The attack hitbox is a child of the cypress, so it moves with the tree. Its box and the player's box are tested in world space. The scene's `ginkgo.health` component sets maximum health, and `ginkgo.cypress` sets windup, damage, recovery time, and the attack hitbox ID. Each Play session starts at full health.

### Try the dash-slash combo

1. Start **Play** and point at the cypress. Tap and release **W** twice quickly to dash toward it. The default second-press window is 230 ms. `dash_speed` in the attached movement script controls the speed.
2. Click the cypress during the dash or while **COMBO READY** is displayed. Within reach, the slash takes you through a semicircle around the tree and deals 35 damage. You can also click to use a regular forward sweep for 25 damage.
3. Try a slash on the audible beat while the cypress's windup is gold. A timed hit interrupts the slam and flashes teal. Off-beat hits still deal damage. The cypress starts its normal windup ahead of a 120 BPM metronome beat so there is time to react. The click is graded from the audio clock when it occurs, including when the slash is queued.

If the audio device is unavailable, movement and damage remain playable while beat grading is unavailable. A defeated cypress stops attacking. **Stop**, then **Play**, restores both health bars.

## Profile Play mode

```powershell
cargo run -p scene-viewer --release --locked --offline
```

Start **Play** and press **F3**. Move with WASD to collect samples. The overlay reports the 95th percentile (p95) for the complete update, scripts, world transforms, collision, viewport sync, software drawing, and window presentation. It also shows transforms updated per simulation step and how much simulation time the fixed-step clock dropped during catch-up.

- **F9** exports the latest capture as `ginkgo-profile-*.csv` in the directory you launched from. The CSV stores update and redraw events separately and records times in nanoseconds. Redraw intervals measure how often the editor drew a frame. A still room can go longer between draws.
- **F3** again stops recording and hides the overlay. You can export the last capture after turning it off or stopping Play. Enabling capture or starting a new Play session with capture enabled starts a fresh capture. Each capture retains its latest 4,096 events.
- Capture starts off. Play uses the same movement and collision path with capture on or off.

Run the repeatable release benchmark with:

```powershell
cargo run -p scene-viewer --release --locked --offline -- --benchmark
```

The benchmark runs the swamp room, a 100-object scenery variant, and flat-color and textured versions of a 65,536-cell map. It holds a repeatable movement pattern for 120 warmup and 600 measured frames per room. It reports median, p95, p99, and maximum update and draw times. Drawing happens into a 1180 × 690 buffer, so the benchmark excludes native window presentation and input latency.

The renderer visits cells covered by the camera. Play builds a separate index of solid cells once and queries that index across the mover's path. Terrain uses shared scene snapshots, so cloning a room to start Play or rebuild an object does not copy the tile grid.

On the Windows development machine, the median p95 across three runs went from 23.9 to 15.6 microseconds for the swamp update and from 139.5 to 14.9 microseconds for the 100-object update. The stress run fell from 100 transformed objects per step to one. Drawing remained the largest measured stage. The stress test checks the transform count in the regular test suite, independent of the machine's speed.

The [world transform cache](crates/engine-scene/src/transforms.rs) updates moved objects and their descendants in parent-first order. The encounter and the viewport use those same poses. The [profiling backend](crates/engine-core/src/profile.rs) stores and summarizes bounded captures independently of the editor UI.

## Attach movement to an object

Select an object in the editor and click **Scripts → + Attach**. Choose a `.rhai` file from the project’s `scripts` folder, or use **Enter Path** for a file elsewhere in the project. Play runs the object's attachments in list order with their script defaults. **Remove** detaches a script from the selected object, and **Undo**, **Redo**, and **Save** work on attachments like other scene edits.

Click an attached script to see its declared settings. Enter a number, an integer, a vector such as `1.3, 1.3`, or a project-relative texture or sound path, depending on the property. **Override** marks a value stored on that object. **Reset** removes the override so the script supplies the default. Run Play to try the changes, and **Save** to keep them in the scene. Reopen the script’s settings after editing its declarations on disk.

The [movement script](scripts/move_2d.rhai) owns the movement calculation, including the speed and how diagonal input is handled. The [swamp scene](scenes/swamp-test.scene.json) attaches it to **Player Spawn**. WASD is routed to the object marked `ginkgo.player_spawn`. The editor stores per-object overrides in the `properties` map of the attachment.

```json
"engine.scripts": [
  {
    "file": "scripts/move_2d.rhai",
    "properties": {
      "move_speed": 5.0,
      "size": [1.3, 1.3],
      "layer": 2
    }
  }
]
```

- `properties()` declares the settings and their defaults. Objects can override those defaults independently. This script also accepts optional `texture` and `move_sound` paths. Use paths relative to the project folder.
- `start(properties)` requests setup changes. `update(dt, input, properties)` requests movement and can request a sound when movement starts. Play applies movement, size, drawing layer, and texture to the live scene. Both hooks can request a one-shot sound using `play_sound`.
- An object can list multiple scripts. The engine compiles each file once per loaded runtime and runs the hooks in attachment order. Each hook returns requests for its own object. Objects with an empty or absent attachment list produce no script effects.

Run the walkthrough to see what the attachment changes.

```text
cargo test -p engine-script --test movement_script --locked --offline only_the_attached_object_moves -- --nocapture
```

The test supplies half a second of rightward input. Player Spawn requests a move of 2.5 units and the cypress returns no script effects. In VS Code, debug [the walkthrough test](crates/engine-script/tests/movement_script.rs) and step over `ScriptRuntime::load` and the two `update` calls.

### Put a texture on an object

The swamp room’s **Player Spawn** comes with the [swamp explorer sprite](assets/sprites/swamp-explorer.png), a single standing frame. Start **Play** to see it or assign another PNG with the steps below.

1. Place a static PNG inside the project, for example `assets/player.png`. Transparent pixels are supported.
2. In the Inspector, open **Player Spawn → Scripts → move_2d.rhai**. Enter the PNG’s project-relative path in `texture` and press **Enter**.
3. Start **Play**. The image draws inside the object’s rectangle at the script’s `size`, with its transform and render layer. Set `size` to match the image’s aspect ratio if needed. **Reset** clears the path override on Player Spawn so the movement script uses its empty texture default.

Play caches decoded images for the session. A missing or unreadable texture shows a warning and uses the object’s shape. Stop and start Play to pick up changes to the PNG on disk. Scripts can request a texture from `start` or `update`. A texture request on an object with a transform and no authored shape creates a rectangle for that Play session.

### Play a sound from a script

The swamp player uses [swamp-step.wav](assets/sounds/swamp-step.wav). In **Play**, tap a movement key, release it, then tap again. The script plays one sound each time movement starts. The 120 BPM metronome continues on the same audio stream.

To change the sound, open **Player Spawn → Scripts → move_2d.rhai** and edit `move_sound` to a project-relative WAV path. **Reset** inherits the script’s empty default. The engine accepts mono and stereo WAV effects, mixes them to mono, and caches decoded clips for the current play session. Restart Play after editing a WAV on disk.

## Playback and simulation clocks

Use elapsed frame time to schedule simulation updates. The native test samples the audio output clock in the key event handler, estimates the song position from the device's projected playback timestamp, and passes it to the beat grid. Drawing queries that same clock independently through the window event loop. The headless trial supplies synthetic song positions for repeatable tests. The caller supplies the BPM, first beat offset, and judgment windows.
