# FBX Retarget

Free, local, open source desktop tool that batch converts Mixamo animations to the Unreal mannequin (UE5, UE4). No account, no limits, no network access.

**Status:** early development. Retargeting a single Mixamo file to the UE5 mannequin is implemented on the command line but has not been verified in Unreal yet. UE4, batch conversion and the app UI are not implemented.

## Development

Requires Node.js, Rust and the MSVC build tools.

```sh
npm install
npm run tauri dev
cargo test --workspace
```

Command line:

```sh
cargo run -p retarget-cli -- inspect in.fbx
cargo run -p retarget-cli -- roundtrip in.fbx out.fbx [--take NAME] [--force]
cargo run -p retarget-cli -- compare-rest a.fbx b.fbx
cargo run -p retarget-cli -- retarget in.fbx out.fbx --target SKM_Manny.FBX [--root-motion horizontal|full|in-place] [--take NAME] [--force]
cargo run -p retarget-cli -- rest in.fbx out.fbx [--force]
```

## License

GPL-3.0-or-later, see [LICENSE](LICENSE). Mixamo and Epic assets are not part of this repository.
