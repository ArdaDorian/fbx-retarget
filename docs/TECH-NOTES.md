# Technical notes

Items marked "Tested" have been measured. Items marked "Verify" are expectations; check them against a real file.

## Tauri + workspace
- When the root `Cargo.toml` is a workspace, `[profile.release]` moves there; the one in `src-tauri` is ignored.
- `panic = "abort"` from the template must be removed: in a batch job, a panic on a single file would close the whole app.
- `target/` moves to the root: add it to `.gitignore` and to Vite's `server.watch.ignored` list (`**/target/**`, `**/crates/**`).
- Add `exclude = ["reference"]` to the workspace.

## FBX
- **Reading:** `ufbx` 0.11. Per-frame local transforms come from `evaluate_transform`; PreRotation/PostRotation arrive already resolved. It compiles C code and needs MSVC on Windows (Tauri requires it anyway).
- **Writing:** `fbxcel` 0.9 (`writer`). It is low level; the scene structure is built by hand. A working layout is in the `write` function in `fbx_spike/src/main.rs`; the current version is `crates/retarget-core/src/fbx/write.rs`.
- **Null record:** the `AnimationStack` and `AnimationLayer` nodes must end with a null record even if they have no children. If it is missing, Unreal says "There was nothing to import from the provided source data"; `ufbx` and Blender do not notice. `fbxcel` writes this record only for nodes with children (or without attributes), so a `Weight` property with its default value is added to `AnimationLayer`. Regression test: `tests/binary_layout.rs`. Evidence: when `walk_noskin.fbx` was rewritten as is with `fbxcel`, Unreal did not accept it; adding only this record made the file byte-for-byte identical to the original. Blender's `encode_bin.py` has the same exception. (Tested)
- The `A+` flag, `PropertyTemplate`, `SceneInfo` and `RotationActive`, which Mixamo has and we do not, did not fix this error. Whether they are also required is unknown, because they were tried before the null record was fixed (verify).
- Footer padding: Blender's writer writes 16 bytes of padding when the position is already a multiple of 16, `fbxcel` writes 0. The effect on Unreal is unknown (verify).
- Time unit: 1 second = 46186158000 ticks. (Tested)
- Object name format: `Name\0\x01Class`. (Tested)
- Euler order eXYZ: `R = Rz * Ry * Rx`. In `glam` it is decomposed with `EulerRot::ZYX`, which returns `(z, y, x)`. (Tested)
- Before writing to a curve, unwrap angles against the previous frame, otherwise there are 360° jumps. (Tested)
- The FileId, CreationTime and footer constants depend on each other; do not change them separately.
- **Take selection:** the longest take is not reliable. In the tested With Skin file, the empty `Take 001` (3.33 s) is longer than the real `mixamo.com` take (0.97 s); the spike wrote the empty one. The core picks the longest take that contains motion. If none has motion, it picks the longest and warns (a single-pose file is valid). `--take` selects one manually. (Tested)
- If the frame rate does not exactly match 24, 25, 30, 60 or 120 (e.g. 29.97), `TimeMode` is written as custom (14) and the value goes into `CustomFrameRate`. (Tested with `ufbx`)
- Bone names may not be unique; comparison is done by hierarchy path.
- The read-back test uses the same library (`ufbx`); it does not prove that Unreal will open the file.
- The output has no mesh, only the skeleton and animation.
- **Rest pose:** `node.local_transform` is used. On the tested With Skin Mixamo and `SKM_Manny` files it matched the bind pose. `inspect` compares the two and warns if they differ; in that case the bind pose should be used, which is not implemented yet.
- **With Skin ↔ Without Skin** (same walk, `compare-rest`): all 65 bones are shared. The largest angle difference is 1.1° (thumbs). The position difference is 1.54–1.61 cm on all bones, so it is almost entirely a uniform shift of the skeleton. Accepted for now, **to be evaluated in M3**.

## Coordinates
- Mixamo is Y-up, cm. The mannequin FBX from Unreal may use a different axis setup. Convert both scenes to a common space first, then write the output with the target file's settings.
- Do not assume the facing direction. Compute it from the right-left hip vector in both skeletons' rest poses, and align with yaw if they differ.

## Retarget
Per frame, in world space, from root to tip:
```
delta  = source_pose * inverse(source_rest)
target = delta * alignment * target_rest
local  = inverse(parent_world) * target
```
- `alignment`: the shortest rotation that turns the target limb's rest direction into the source's rest direction (A-pose ↔ T-pose). A tip bone takes its parent's, except the head.
- The shortest rotation does not determine the twist around the limb axis. Use the elbow/knee hinge axis as a second reference; twisting in the forearm and hand is the most likely error here.
- Hip position is scaled by the leg length ratio. Translations of other bones stay at the target's rest values; they are not copied from the source.
- Unmapped target bones (twist, metacarpal, intermediate spine) keep their rest local transform.

## Skeleton differences (verify against a real file)
| Area | Mixamo | UE5 | UE4 |
|---|---|---|---|
| Root | none, motion is on `Hips` | `root` → `pelvis` | `root` → `pelvis` |
| Spine | `Spine`, `Spine1`, `Spine2` | `spine_01`…`spine_05` | `spine_01`…`spine_03` |
| Neck | `Neck` | `neck_01`, `neck_02` | `neck_01` |
| Arm | `LeftShoulder`, `LeftArm`, `LeftForeArm`, `LeftHand` | `clavicle_l`, `upperarm_l`, `lowerarm_l`, `hand_l` | same |
| Leg | `LeftUpLeg`, `LeftLeg`, `LeftFoot`, `LeftToeBase` | `thigh_l`, `calf_l`, `foot_l`, `ball_l` | same |
| Finger | `LeftHandIndex1`…`4` (4 is the tip) | `index_metacarpal_l`, `index_01_l`…`03` | `index_01_l`…`03` |

- Starting point for the UE5 spine: Spine→01, Spine1→03, Spine2→05.
- The `ik_foot_*` and `ik_hand_*` bones must follow the transform of the corresponding foot and hand, otherwise feet and hands end up in the wrong place on characters that use IK in Unreal.

## Root motion
- In Mixamo, the motion is on `Hips`. The horizontal part moves to `root`, the rest stays on `pelvis`; the sum of the two must not change (write a test).
- Modes: horizontal (default), horizontal + vertical (jumping, climbing), off (in place).

## Metrics
- **Limb direction:** the angle between the bone-to-child vectors of mapped bones in source and target.
- **Foot sliding:** horizontal sliding while the foot is on the ground (height and speed threshold), relative to the source.
- **Jitter:** angular acceleration across consecutive frames, relative to the source.
- **Penetration:** the largest distance the foot and toe tip go below the ground.
