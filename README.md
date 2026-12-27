# FBX Retarget

Free, local, open source desktop tool that batch converts Mixamo animations to the Unreal mannequin (UE5, UE4). No account, no limits, no network access.

**Status:** early development. Reading and writing FBX skeletons and animation works from the command line; retargeting is not implemented yet.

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
```

## License

GPL-3.0-or-later, see [LICENSE](LICENSE). Mixamo and Epic assets are not part of this repository.
