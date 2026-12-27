//! Checks the bytes of the written file. Reading it back with `ufbx` is not enough:
//! `ufbx` and Blender accept files that the FBX SDK, and so Unreal, reads without animation.

mod common;

use common::{moving_clip, skeleton, still_clip};
use retarget_core::fbx::to_bytes;

const FILE_HEADER: usize = 27;
/// FBX 7.4 node header: end offset, attribute count, attribute length (u32), name length (u8).
/// A header of zeros is the null record that ends a list of child nodes.
const NODE_HEADER: usize = 13;

struct RawNode {
    name: String,
    ends_with_null_record: bool,
}

fn u32_at(data: &[u8], at: usize) -> usize {
    u32::from_le_bytes(data[at..at + 4].try_into().unwrap()) as usize
}

/// Reads the node at `at` and its children. Returns the position after it and whether it
/// was a null record.
fn walk(data: &[u8], at: usize, out: &mut Vec<RawNode>) -> (usize, bool) {
    let end = u32_at(data, at);
    if end == 0 {
        assert_eq!(data[at..at + NODE_HEADER], [0; NODE_HEADER]);
        return (at + NODE_HEADER, true);
    }
    let name_start = at + NODE_HEADER;
    let name_end = name_start + data[name_start - 1] as usize;
    let index = out.len();
    out.push(RawNode {
        name: String::from_utf8(data[name_start..name_end].into()).unwrap(),
        ends_with_null_record: false,
    });
    let mut position = name_end + u32_at(data, at + 8);
    while position < end {
        let (next, is_null) = walk(data, position, out);
        position = next;
        out[index].ends_with_null_record = is_null;
    }
    assert_eq!(position, end, "{} has a wrong end offset", out[index].name);
    (end, false)
}

fn nodes(data: &[u8]) -> Vec<RawNode> {
    assert_eq!(u32_at(data, 23), 7400);
    let (mut out, mut position) = (vec![], FILE_HEADER);
    loop {
        let (next, is_null) = walk(data, position, &mut out);
        if is_null {
            return out;
        }
        position = next;
    }
}

/// The FBX SDK drops the whole animation when these nodes have no null record, and Unreal
/// then reports "There was nothing to import". `fbxcel` only writes one after child nodes.
#[test]
fn animation_stacks_and_layers_end_with_a_null_record() {
    let skeleton = skeleton(30.0);
    let clips = [
        moving_clip(&skeleton, "walk", 10),
        still_clip(&skeleton, "pose", 1),
    ];
    let nodes = nodes(&to_bytes(&skeleton, &clips).unwrap());
    for name in ["AnimationStack", "AnimationLayer"] {
        let found: Vec<_> = nodes.iter().filter(|n| n.name == name).collect();
        assert_eq!(found.len(), clips.len(), "{name}");
        assert!(found.iter().all(|n| n.ends_with_null_record), "{name}");
    }
}
