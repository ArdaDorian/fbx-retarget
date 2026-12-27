# FBX Retarget

A local, open source desktop tool that batch converts Mixamo animations to the Unreal mannequin (UE5, UE4).
Tauri 2 + React + TypeScript UI, Rust core. Windows is the first target platform.

**Why it exists:** The free converter people use today processes files one at a time; batch conversion and sending directly to Unreal/Blender require a subscription. In this tool both are free, with no account and no limits.

Read first: `docs/DESIGN.md` (product, flow, roadmap). Before touching FBX or retarget code: `docs/TECH-NOTES.md`.

## Status
- **M0 and M1 are done.** `retarget-core` reads, writes and compares FBX. The user imported the `walk_skin` and `walk_noskin` round trip outputs into Unreal and they match the originals.
- **M2 is done** for Mixamo and UE5: `profiles/*.json`, recognition and validation. The UE4 profile waits for a real UE4 mannequin FBX.
- **M3 is done** (single file retarget). The user imported all five outputs onto `SK_Mannequin` in Unreal and they play correctly. Feet sink slightly into the floor in two places of the dance; foot IK is planned for after v0.1. Twist bones stay at rest by decision: the wrist looked fine.
- The code for M4 (batch conversion and UI) is written. **At a STOP point:** the user has not tried the window yet, nor imported an output with the new take name into Unreal; do not move on to M5 until both are done.
- `reference/fbx_spike`: the experiment the core grew out of. Its take selection is faulty (it can pick an empty take); the fixed version is in the core.
- `reference/python/mixamo_to_ue5.py`: a working Blender draft of the retarget math. Only tried with synthetic skeletons.
- `reference/` is a read-only example. Port from it, but do not change it or add it to the build.

## Layout
```
src/                  React UI
src-tauri/            Tauri shell: thin commands, NO business logic
crates/retarget-core/ FBX read/write, profiles, mapping, retarget, metrics, batches. Does NOT depend on Tauri
crates/retarget-cli/  Runs the core from the terminal, for tests and debugging
profiles/             Skeleton profiles (JSON)
test-data/            The user's FBX files, not committed to git
```

## Commands
- App: `npm run tauri dev`
- Test: `cargo test --workspace`
- Check: `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --check`, `npm run build`

Before considering a task done, run the test and check commands and report the result as it is.

## Invariant rules
1. **No Python process.** The app requires no Python, Blender or sidecar. Python is used only in short send scripts that run inside Unreal/Blender.
2. **Retargeting is math.** No model generates per-frame rotations.
3. **No AI in v0.1.** Do not do v0.2 or v0.3 work, including its infrastructure, unless asked.
4. **Fully local.** No accounts, telemetry or internet requests.
5. **License is GPL-3.0-or-later.** Every added dependency must be GPL compatible.
6. **Mixamo and Epic files do not go into the repo.** Do not commit models, animations or pose data extracted from them. Profiles contain only bone names and roles.
7. **Mixamo data is not used for AI training or AI testing.** Adobe's terms forbid it.
8. **Never overwrite the user's files.** Output goes to a separate folder.

## Ways of working
- No commit, push or adding a remote until the user says so.
- Talk to the user in Turkish. Code, comments, commits and docs are in English.
- One milestone at a time (`docs/DESIGN.md`, Roadmap). At the start of a milestone, present a short plan and get approval.
- At points marked **STOP**, do not continue until the user has tried it in Unreal. You cannot run Unreal, so do not say something untested "works".
- Before adding a new dependency, state the reason in one sentence.
- Core errors are typed (`thiserror`). Do not use `unwrap`/`expect` on paths that process user files.
- Do not guess bone names or FBX behavior; read them from the real files in `test-data/`.
