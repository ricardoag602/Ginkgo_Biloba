# Ginkgo Biloba Rust workspace

This workspace starts a reusable 2D engine for music-driven games and a separate game crate for **Ginkgo Biloba**.

| Crate | First capabilities |
| --- | --- |
| `engine-core` | Fixed-step simulation timing with bounded catch-up, plus timestamped logical button transitions. |
| `engine-2d` | 2D transforms, camera projection, hitboxes, and swept projectile checks. |
| `engine-audio` | Native PCM output and an audible playback estimate from device timestamps. |
| `engine-rhythm` | Audio frame conversion, beat phase, and configurable timing windows. |
| `engine-scene` | Versioned JSON rooms, object hierarchies, typed components, and validated saves. |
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

The editor opens the [Swamp Test Room](scenes/swamp-test.scene.json) in Scene view. The hierarchy displays parent and child objects, and the inspector shows the selected object's properties. Try this first.

1. Click the green cypress in the viewport. Check that **Cypress Tank** is highlighted in the hierarchy. Click its hierarchy row to select the same object from there.
2. Click **Position X**, type `5`, and press **Enter**. The cypress moves in the viewport. Click **Undo** to move it back, then **Redo** to restore the edit.
3. Click **Windup (ms)**, type `500`, and press **Enter**. The inspector now shows 500 ms.
4. Click **Save Copy**, then press **R**. The editor makes the copy active and reopens it from disk. Both edits should still be visible when you select the cypress.

Copies are saved beside the source scene as `swamp-test-edited.scene.json`, with a number appended if that name already exists. Each save uses a fresh filename. Reopening requires a saved scene, so save a copy or undo unsaved edits first.

| Control | Action |
| --- | --- |
| Left click | Select a shape or hierarchy row, or focus an inspector field. |
| Right drag | Pan the Scene camera. |
| Mouse wheel | Zoom Scene view around the cursor. |
| Scene / Game or Tab | Switch between Scene view and the first usable camera defined in the room. |
| Home | Reset the Scene camera. |
| Enter | Apply the value in the focused field. |
| Ctrl+Z | Undo the last committed edit, or cancel a focused field edit. |
| Redo, Ctrl+Y, or Ctrl+Shift+Z | Reapply the next undone edit. |
| Save Copy or Ctrl+Shift+S | Save a new copy and make it active. |
| R | Reopen the active scene from disk. |
| Esc | Cancel a focused edit or close the editor. |

To start with a different room, pass its path after `--`. Shapes use the `engine.shape_2d` component for kind, size, and RGB color. They inherit parent transforms, and later shapes in the file receive clicks first where shapes overlap.

Committing a new change after undoing clears the redo history. Reopening a scene starts a fresh edit history.

The hierarchy, inspector, and viewport are independent panels. Each reads from the same editor state, and edits go through the [editor actions](crates/scene-viewer/src/editor.rs). The default theme and panel dimensions live in [UI settings](crates/scene-viewer/src/view/ui.rs). The startup code supplies the cypress windup as a field definition, so the inspector can draw and edit that value through its generic number field. [Field definitions](crates/scene-viewer/src/main.rs)

## Attach movement to an object

The [movement script](scripts/move_2d.rhai) owns the movement calculation, including the speed and how diagonal input is handled. The [swamp scene](scenes/swamp-test.scene.json) attaches it to **Player Spawn**. To attach it to another object, add this entry to that object's `components` map.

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
- `start(properties)` requests setup changes such as size, drawing layer, and texture. `update(dt, input, properties)` requests a movement delta and can request a sound when movement starts. The Play runtime can apply those requests to its live scene and pass asset references to the renderer and audio system.
- An object can list multiple scripts. The engine compiles each file once per loaded runtime and runs the hooks in attachment order. Each hook returns requests for its own object. Objects with an empty or absent attachment list produce no script effects.

Run the walkthrough to see what the attachment changes.

```text
cargo test -p engine-script --test movement_script --locked --offline only_the_attached_object_moves -- --nocapture
```

The test supplies half a second of rightward input. Player Spawn requests a move of 2.5 units and the cypress returns no script effects. In VS Code, debug [the walkthrough test](crates/engine-script/tests/movement_script.rs) and step over `ScriptRuntime::load` and the two `update` calls.

## Playback and simulation clocks

Use elapsed frame time to schedule simulation updates. The native test samples the audio output clock in the key event handler, estimates the song position from the device's projected playback timestamp, and passes it to the beat grid. Drawing queries that same clock independently through the window event loop. The headless trial supplies synthetic song positions for repeatable tests. The caller supplies the BPM, first beat offset, and judgment windows.
