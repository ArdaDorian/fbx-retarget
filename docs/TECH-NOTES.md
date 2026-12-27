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
- **Null record:** the `AnimationStack` and `AnimationLayer` nodes must end with a null record even if they have no children. If it is missing, Unreal says "There was nothing to import from the provided source data"; `ufbx` and Blender do not notice. `fbxcel` writes this record only for nodes with children (or without attributes), so a `Weight` property with its default value is added to `AnimationLayer`. Regression test: `tests/binary_layout.rs`. Evidence: when `walk_noskin.fbx` was rewritten as is with `fbxcel`, Unreal did not accept it; adding only this record made the file byte-for-byte identical to the original. Blender's `encode_bin.py` has the same exception. With the fix, Unreal imports our output and it matches the original. (Tested)
- The `A+` flag, `PropertyTemplate`, `SceneInfo` and `RotationActive`, which Mixamo has and we do not, are not required: our output is written without them and Unreal imports it correctly. (Tested)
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
- **With Skin ↔ Without Skin** (same walk, `compare-rest`): all 65 bones are shared. The largest angle difference is 1.1° (thumbs). The position difference is 1.54–1.61 cm on all bones, so it is almost entirely a uniform shift of the skeleton, along the forward axis. The shift does not reach the retarget result, because the hips start above the target's rest position: bone positions agree to 0.0001 cm. The thumb angle difference does, as up to 0.83° of rotation on `thumb_03_r`. (Tested)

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
- `alignment` turns the target limb's rest direction into the source's (A-pose ↔ T-pose) for arms, hands, legs and fingers. A finger tip takes its parent's. The torso, clavicles and feet are not aligned: they only take the rotation difference, so the target keeps its own spine curve and flat feet.
- A direction does not determine the twist around the limb, so there is a second reference: the elbow/knee hinge for arms and legs, the index-to-pinky direction for hands and fingers, the palm normal for thumbs.
- The Mixamo elbow is perfectly straight in the rest pose (0.00°) and shows no hinge. Limbs bent less than 10° take it from the body instead: elbows bend forward from a T-pose, knees backward. In `walk_skin.fbx` the real elbow bend plane matches this axis to 0.00°. (Tested)
- Direction, bend plane and palm errors are zero by construction. They catch bugs, they do not prove quality. The hinge metric is independent: it is not zero in mocap clips (up to 57° in `dance.fbx`), but source and target agree.
- The bend between two mapped spine or neck bones is spread over the bones in between. It halves the largest bend of a single joint (54° → 27° in `dance.fbx`) and moves the hands by up to 7 cm (`jump.fbx`).
- **Known limit:** Manny's foot is longer than Mixamo's for its leg length (16.8 cm against 13.8 × 0.962). When the heel lifts, the toe joint goes up to 4.9 cm below its rest height, and standing feet slide more than in the source. Ankle height is right to about 0.6 cm on average. In Unreal it shows as feet sinking slightly into the floor in two places of `dance.fbx`; walk and jump look right. Fixing this needs foot IK, planned for after v0.1.
- Hip position is scaled by the leg length ratio. Translations of other bones stay at the target's rest values; they are not copied from the source.
- Other unmapped target bones (twist, metacarpal) keep their rest local transform. With up to 65° of hand twist (`dance.fbx`) the wrist still looks fine in Unreal, so twist is not spread over the forearm twist bones. (Tested)

## Skeleton differences
The Mixamo and UE5 columns were read from `walk_skin.fbx`, `walk_noskin.fbx` and `SKM_Manny.FBX` (Tested). The UE4 column is not confirmed with a real file, and there is no UE4 profile yet (verify).

| Area | Mixamo | UE5 | UE4 |
|---|---|---|---|
| Root | none, motion is on `Hips` | `root` → `pelvis` | `root` → `pelvis` |
| Spine | `Spine`, `Spine1`, `Spine2` | `spine_01`…`spine_05` | `spine_01`…`spine_03` |
| Neck | `Neck` | `neck_01`, `neck_02` | `neck_01` |
| Arm | `LeftShoulder`, `LeftArm`, `LeftForeArm`, `LeftHand` | `clavicle_l`, `upperarm_l`, `lowerarm_l`, `hand_l` | same |
| Leg | `LeftUpLeg`, `LeftLeg`, `LeftFoot`, `LeftToeBase` | `thigh_l`, `calf_l`, `foot_l`, `ball_l` | same |
| Finger | `LeftHandIndex1`…`4` (4 is the tip) | `index_metacarpal_l`, `index_01_l`…`03`; the thumb has no metacarpal | `index_01_l`…`03` |

- Starting point for the UE5 spine: Spine→01, Spine1→03, Spine2→05.
- The `ik_foot_*` and `ik_hand_*` bones must follow the transform of the corresponding foot and hand, otherwise feet and hands end up in the wrong place on characters that use IK in Unreal. The profile lists them under `follow`. In `SKM_Manny` they coincide exactly with the bone they follow. (Tested)

## Root motion
- In Mixamo, the motion is on `Hips`. The horizontal part moves to `root`, the rest stays on `pelvis`; the sum of the two must not change (write a test).
- Modes: horizontal (default), horizontal + vertical (jumping, climbing), off (in place).
- The root bone starts at the origin in the first frame, wherever the source starts. The sum therefore equals the source path minus its starting point.
- Turning stays on `pelvis`; the root bone does not rotate.

## Metrics
- **Bend plane** of elbow and knee is only measured above a bend of 20°. **Palm** compares the palm normals. **Hand twist** is the twist of the hand around the forearm since the rest pose.
- **Limb direction:** the angle between the bone-to-child vectors of mapped bones in source and target.
- **Foot sliding:** horizontal sliding while the foot is on the ground (height and speed threshold), relative to the source.
- **Jitter:** angular acceleration across consecutive frames, relative to the source.
- **Foot sink:** how much deeper than the source the feet go in the same frame. Above 6 cm a batch warns; 4.9 cm in `dance.fbx` was judged acceptable in Unreal.
- **Penetration:** the largest distance the foot and toe joints go below their rest height.
