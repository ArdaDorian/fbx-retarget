# Design

## Scope
- **v0.1:** batch Mixamo → UE5 and UE4 conversion, root motion, sending to Unreal and Blender, a drag-and-drop window. No AI.
- **v0.2:** 3D preview (three.js), an AI model that recognizes bone structure, humanoid rigs other than Mixamo.
- **v0.3:** MCP server (`rmcp`), AI that fixes results on command, foot contact model.
- **After v0.1, not scheduled:** foot IK, so that feet neither sink into the floor nor slide (see the known limit in `TECH-NOTES.md`).
- **Later:** Unity, creature rigs.
- **Out of scope:** auto-rigging, skin weight painting, animation generation.

## Profile
The code is not specific to any skeleton. Each skeleton is a JSON file that maps bone names to shared roles. No map is written per pair: source → role → target.

```json
{
  "format_version": 1,
  "id": "mixamo",
  "name": "Mixamo",
  "strip_prefix": ["^mixamorig\\d*:"],
  "roles": { "hips": "Hips", "upper_arm.L": "LeftArm" },
  "required": ["hips", "head", "upper_arm.L"],
  "follow": {}
}
```

`format_version` is checked first; an unsupported version is an error. Unknown fields are errors too, so pose data cannot slip in. Role names are listed in `crates/retarget-core/src/profile/role.rs`. Bones without a role (twist, metacarpal, IK) are listed, not treated as errors. Two bones with the same role are an error. `follow` is optional and names bones that copy the world transform of a role, such as `"ik_foot_l": "foot.L"`.

The target mannequin's pose and proportions are NOT in the profile. The user provides the `SKM_Manny` FBX from Unreal once; the app reads it and stores it in the user's app data folder.

## Product flow
1. The folder and target skeleton are selected.
2. The profile is **always** checked: the prefix is stripped; names, hierarchy and required bones are compared.
3. If it matches, retarget.
4. If it does not: in v0.1, a clear error and a list of missing bones. In v0.2, AI with the user's permission, manual mapping without it; once the user approves, a new profile is saved.
5. The result is measured: limb direction error, foot sliding, jitter, ground penetration.
6. It is sent, or stays in the output folder.

In a batch job, files are grouped by skeleton; questions are asked per skeleton, not per file. A broken file does not stop the others, and a report is produced at the end.

## Roadmap (v0.1)
The numbers are initial suggestions, to be updated with the user after the first measurements.

### M0 · Project skeleton
Cargo workspace, crates, LICENSE (GPL-3.0), .gitignore. CI (Windows) is added when the repo goes to GitHub.
**Done when:** the check commands are clean and the window opens.

### M1 · FBX read/write
`fbx_spike` is moved into the core, split into modules. Unit tests are written with a small skeleton generated in code (no FBX goes into the repo).
CLI: `retarget-cli roundtrip in.fbx out.fbx [--take "name"] [--force]`, `retarget-cli inspect in.fbx`, `retarget-cli compare-rest a.fbx b.fbx`.
**Done when:** on reading back, position difference ≤ 0.01 units, angle difference ≤ 0.05°.
**STOP:** the user imports the output into Unreal onto the original Mixamo skeleton and compares. If Unreal cannot open it, solve that first.

### M2 · Profiles
Mixamo and UE5 profiles; loading, validation, auto-detection. The UE4 profile is added once a real UE4 mannequin FBX is available.
**Done when:** all required bones match on the `test-data` files, and a missing bone produces a clear error.

### M3 · Single file retarget
Pose correction, rotation transfer, root motion, IK bones, metrics.
CLI: `retarget-cli retarget in.fbx out.fbx --target SKM_Manny.FBX [--root-motion horizontal|full|in-place]`, `retarget-cli rest in.fbx out.fbx`.
**Done when:** mean limb direction error < 5°, root motion is on the `root` bone.
**STOP:** the user tries it on Manny in Unreal. Shoulders, hands and feet get particular attention.

### M4 · Batch conversion and UI
Folder or file drag-and-drop, parallel processing, progress, cancel, result report.
- Adding files does not start anything. "Convert" is disabled while something is missing and says what. Settings and the list are locked during a conversion.
- Subfolders are kept in the output. Two inputs that would share an output name get a number.
- When outputs exist, the app asks: Skip (default), Keep both or Replace. Inputs are never replaced, and their own folder cannot be the output folder.
- A file is written under a temporary name, read back, compared, and only then moved into place. Cancelling, a failure or closing the window leaves no partial files.
- Files with warnings count as converted. Warnings: feet more than 6 cm deeper below the floor than in the source, no motion, more than one take with motion.
- The take is named after the input file, reduced to ASCII letters, digits, `_` and `-`.
- Up to 8 files at once, leaving one core free. Each file is guarded against panics. A memory error inside the C code of ufbx would still close the app; accepted.

CLI: `retarget-cli batch <file or folder>... --out <folder> --target SKM_Manny.FBX [--root-motion ...] [--existing skip|keep-both|replace] [--workers n]`.
**Done when:** 50 files in one operation; a broken file among them does not stop the others, and the UI does not freeze.
**STOP:** the user tries the window and imports an output into Unreal to check the take name.

### M5 · Sending
Unreal: the Python Remote Execution protocol is spoken from Rust, FBX files are imported with the chosen Skeleton. Blender: a small add-on (GPL). If there is no connection, the screen says what to do.
**STOP:** the user tries it with an open Unreal project.

### M6 · Release
Windows installer, English README, demo video.
**Done when:** a new user gets from installation to their first batch conversion in 5 minutes.
