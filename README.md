# Ginkgo Biloba Rust workspace

This workspace starts a reusable 2D engine for music-driven games and a separate game crate for **Ginkgo Biloba**.

| Crate | First capabilities |
| --- | --- |
| `engine-core` | Fixed-step simulation timing with bounded catch-up, plus timestamped logical button transitions. |
| `engine-2d` | Axis-aligned hitboxes and swept segment checks for fast projectiles. |
| `engine-audio` | Native PCM output and an audible playback estimate from device timestamps. |
| `engine-rhythm` | Audio frame conversion, beat phase, and configurable timing windows. |
| `engine-scene` | Versioned JSON rooms, object hierarchies, typed components, and validated saves. |
| `ginkgo-game` | A headless comparison of baseline shots and shots that can interrupt a cypress tank on the beat. |
| `rhythm-test` | A native 120 BPM click track, visual pulse, and keyboard timing test. |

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

## Playback and simulation clocks

Use elapsed frame time to schedule simulation updates. The native test samples the audio output clock in the key event handler, estimates the song position from the device's projected playback timestamp, and passes it to the beat grid. Drawing queries that same clock independently through the window event loop. The headless trial supplies synthetic song positions for repeatable tests. The caller supplies the BPM, first beat offset, and judgment windows.
