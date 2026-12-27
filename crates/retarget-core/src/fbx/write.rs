use crate::model::{Clip, Settings, Skeleton};
use crate::{Error, Result};
use fbxcel::low::{FbxVersion, v7400::ArrayAttributeEncoding};
use fbxcel::writer::v7400::binary::{Error as WriterError, FbxFooter, Writer};
use glam::{DMat4, DQuat, DVec3, EulerRot};
use std::fs::OpenOptions;
use std::io::{Cursor, Seek, Write};
use std::path::Path;

/// FBX time unit: ticks per second.
const TICKS: f64 = 46_186_158_000.0;
// FILE_ID, CREATION_TIME and FOOTER_ID depend on each other. Never change just one.
const FILE_ID: [u8; 16] = *b"\x28\xb3\x2a\xeb\xb6\x24\xcc\xc2\xbf\xc8\xb0\x2a\xa9\x2b\xfc\xf1";
const FOOTER_ID: [u8; 16] = *b"\xfa\xbc\xab\x09\xd0\xc8\xd4\x66\xb1\x76\xfb\x83\x1c\xf7\x26\x7e";
const CREATION_TIME: &str = "1970-01-01 10:00:00:000";
const CREATOR: &str = concat!("fbx-retarget ", env!("CARGO_PKG_VERSION"));
const LINEAR_KEY: i32 = 24836;
/// A channel that stays within this range is stored as a single key.
const STILL: f64 = 1e-9;
const COMPONENTS: [&str; 3] = ["d|X", "d|Y", "d|Z"];

/// Writes the skeleton and clips to `path`. An existing file is only replaced when
/// `overwrite` is set.
pub fn write_file(path: &Path, skeleton: &Skeleton, clips: &[Clip], overwrite: bool) -> Result<()> {
    let bytes = to_bytes(skeleton, clips)?;
    let mut options = OpenOptions::new();
    options.write(true);
    if overwrite {
        options.create(true).truncate(true);
    } else {
        options.create_new(true);
    }
    options
        .open(path)
        .and_then(|mut file| file.write_all(&bytes))
        .map_err(|source| Error::WriteFile {
            path: path.into(),
            source,
        })
}

/// Encodes the skeleton and clips as binary FBX 7.4. The first clip is the active one.
pub fn to_bytes(skeleton: &Skeleton, clips: &[Clip]) -> Result<Vec<u8>> {
    validate(skeleton, clips)?;
    let document = build(skeleton, clips);
    encode(&document).map_err(|e| Error::Encode(e.to_string()))
}

fn validate(skeleton: &Skeleton, clips: &[Clip]) -> Result<()> {
    let invalid = |message: String| Err(Error::InvalidDocument(message));
    let bones = skeleton.bones.len();
    if clips.is_empty() {
        return invalid("no clip".into());
    }
    if !(skeleton.settings.fps > 0.0 && skeleton.settings.fps.is_finite()) {
        return invalid(format!("frame rate {}", skeleton.settings.fps));
    }
    for (i, bone) in skeleton.bones.iter().enumerate() {
        if bone.parent.is_some_and(|p| p >= i) {
            return invalid(format!("{} comes before its parent", bone.name));
        }
    }
    for clip in clips {
        if clip.frames.is_empty() || clip.frames.iter().any(|f| f.len() != bones) {
            return invalid(format!("clip \"{}\" does not fit the skeleton", clip.name));
        }
    }
    Ok(())
}

// ---------- Generic node tree ----------

enum Attr {
    Bool(bool),
    I32(i32),
    I64(i64),
    F64(f64),
    Str(String),
    Binary(Vec<u8>),
    ArrI32(Vec<i32>),
    ArrI64(Vec<i64>),
    ArrF32(Vec<f32>),
    ArrF64(Vec<f64>),
}

struct Node {
    name: &'static str,
    attrs: Vec<Attr>,
    children: Vec<Node>,
}

fn node(name: &'static str, attrs: Vec<Attr>, children: Vec<Node>) -> Node {
    Node {
        name,
        attrs,
        children,
    }
}

fn leaf(name: &'static str, attr: Attr) -> Node {
    node(name, vec![attr], vec![])
}

fn string(value: &str) -> Attr {
    Attr::Str(value.into())
}

/// Object names are stored as `Name\0\x01Class`.
fn object_name(name: &str, class: &str) -> Attr {
    Attr::Str(format!("{name}\u{0}\u{1}{class}"))
}

fn property(name: &str, kind: &str, label: &str, flags: &str, values: Vec<Attr>) -> Node {
    let mut attrs = vec![string(name), string(kind), string(label), string(flags)];
    attrs.extend(values);
    node("P", attrs, vec![])
}

fn vector_property(name: &str, v: DVec3) -> Node {
    let values = v.to_array().map(Attr::F64).into();
    property(name, name, "", "A", values)
}

fn int_property(name: &str, value: i32) -> Node {
    property(name, "int", "Integer", "", vec![Attr::I32(value)])
}

fn enum_property(name: &str, value: i32) -> Node {
    property(name, "enum", "", "", vec![Attr::I32(value)])
}

fn double_property(name: &str, value: f64) -> Node {
    property(name, "double", "Number", "", vec![Attr::F64(value)])
}

fn time_property(name: &str, ticks: i64) -> Node {
    property(name, "KTime", "Time", "", vec![Attr::I64(ticks)])
}

fn encode(document: &[Node]) -> std::result::Result<Vec<u8>, WriterError> {
    let mut writer = Writer::new(Cursor::new(Vec::new()), FbxVersion::V7_4)?;
    for node in document {
        emit(&mut writer, node)?;
    }
    let footer = FbxFooter {
        unknown1: Some(&FOOTER_ID),
        ..Default::default()
    };
    Ok(writer.finalize_and_flush(&footer)?.into_inner())
}

fn emit<W: Write + Seek>(
    writer: &mut Writer<W>,
    node: &Node,
) -> std::result::Result<(), WriterError> {
    let zlib = Some(ArrayAttributeEncoding::Zlib);
    let mut attrs = writer.new_node(node.name)?;
    for attr in &node.attrs {
        match attr {
            Attr::Bool(v) => attrs.append_bool(*v)?,
            Attr::I32(v) => attrs.append_i32(*v)?,
            Attr::I64(v) => attrs.append_i64(*v)?,
            Attr::F64(v) => attrs.append_f64(*v)?,
            Attr::Str(v) => attrs.append_string_direct(v)?,
            Attr::Binary(v) => attrs.append_binary_direct(v)?,
            Attr::ArrI32(v) => attrs.append_arr_i32_from_iter(zlib, v.iter().copied())?,
            Attr::ArrI64(v) => attrs.append_arr_i64_from_iter(zlib, v.iter().copied())?,
            Attr::ArrF32(v) => attrs.append_arr_f32_from_iter(zlib, v.iter().copied())?,
            Attr::ArrF64(v) => attrs.append_arr_f64_from_iter(zlib, v.iter().copied())?,
        }
    }
    for child in &node.children {
        emit(writer, child)?;
    }
    writer.close_node()
}

// ---------- Rotation curves ----------

/// FBX eXYZ order, `R = Rz * Ry * Rx`, in degrees.
fn euler(q: DQuat) -> DVec3 {
    let (z, y, x) = q.to_euler(EulerRot::ZYX);
    DVec3::new(x.to_degrees(), y.to_degrees(), z.to_degrees())
}

/// The equivalent of `angles` closest to `previous`, so curves never jump by 360 degrees.
fn unwrap_euler(previous: DVec3, angles: DVec3) -> DVec3 {
    let near = |v: DVec3| v - ((v - previous) / 360.0).round() * 360.0;
    let a = near(angles);
    let b = near(DVec3::new(
        angles.x + 180.0,
        180.0 - angles.y,
        angles.z + 180.0,
    ));
    if a.distance_squared(previous) <= b.distance_squared(previous) {
        a
    } else {
        b
    }
}

fn euler_track(rest: DQuat, rotations: impl Iterator<Item = DQuat>) -> Vec<DVec3> {
    let mut previous = euler(rest);
    rotations
        .map(|q| {
            previous = unwrap_euler(previous, euler(q));
            previous
        })
        .collect()
}

// ---------- Scene ----------

struct Ids(i64);

impl Ids {
    fn next(&mut self) -> i64 {
        self.0 += 1;
        self.0
    }
}

fn connect(child: i64, parent: i64) -> Node {
    let attrs = vec![string("OO"), Attr::I64(child), Attr::I64(parent)];
    node("C", attrs, vec![])
}

fn connect_property(child: i64, parent: i64, property: &str) -> Node {
    let attrs = vec![
        string("OP"),
        Attr::I64(child),
        Attr::I64(parent),
        string(property),
    ];
    node("C", attrs, vec![])
}

/// Objects grouped by type, in the order they are written.
#[derive(Default)]
struct Objects {
    attributes: Vec<Node>,
    models: Vec<Node>,
    poses: Vec<Node>,
    stacks: Vec<Node>,
    layers: Vec<Node>,
    curve_nodes: Vec<Node>,
    curves: Vec<Node>,
    connections: Vec<Node>,
}

fn build(skeleton: &Skeleton, clips: &[Clip]) -> Vec<Node> {
    let mut ids = Ids(1_000_000);
    let mut objects = Objects::default();
    let document_id = ids.next();
    let model_ids = add_skeleton(skeleton, &mut ids, &mut objects);
    for clip in clips {
        add_clip(skeleton, clip, &model_ids, &mut ids, &mut objects);
    }

    let fps = skeleton.settings.fps;
    let last = |clip: &Clip| ticks(clip.frames.len() - 1, fps);
    let longest = clips.iter().map(last).max().unwrap_or(0);
    let active = &clips[0].name; // validated: at least one clip
    let takes = clips.iter().map(|clip| {
        let range = || vec![Attr::I64(0), Attr::I64(last(clip))];
        node(
            "Take",
            vec![string(&clip.name)],
            vec![
                leaf("FileName", string("clip.tak")),
                node("LocalTime", range(), vec![]),
                node("ReferenceTime", range(), vec![]),
            ],
        )
    });
    let takes = std::iter::once(leaf("Current", string(active)))
        .chain(takes)
        .collect();

    let definitions = definitions(&objects);
    let connections = std::mem::take(&mut objects.connections);
    let all_objects = [
        objects.attributes,
        objects.models,
        objects.poses,
        objects.stacks,
        objects.layers,
        objects.curve_nodes,
        objects.curves,
    ]
    .into_iter()
    .flatten()
    .collect();

    vec![
        header(),
        leaf("FileId", Attr::Binary(FILE_ID.to_vec())),
        leaf("CreationTime", string(CREATION_TIME)),
        leaf("Creator", string(CREATOR)),
        global_settings(&skeleton.settings, longest),
        documents(document_id, active),
        node("References", vec![], vec![]),
        definitions,
        node("Objects", vec![], all_objects),
        node("Connections", vec![], connections),
        node("Takes", vec![], takes),
    ]
}

fn ticks(frame: usize, fps: f64) -> i64 {
    (frame as f64 / fps * TICKS).round() as i64
}

/// Adds models, node attributes and the bind pose. Returns the model id of every bone.
fn add_skeleton(skeleton: &Skeleton, ids: &mut Ids, out: &mut Objects) -> Vec<i64> {
    let model_ids: Vec<i64> = skeleton.bones.iter().map(|_| ids.next()).collect();
    let world: Vec<DMat4> = skeleton.world_matrices(&skeleton.rest_locals());
    let mut pose = vec![
        leaf("Type", string("BindPose")),
        leaf("Version", Attr::I32(100)),
        leaf("NbPoseNodes", Attr::I32(model_ids.len() as i32)),
    ];
    for ((bone, &model), world) in skeleton.bones.iter().zip(&model_ids).zip(&world) {
        let (kind, flags) = if bone.is_bone {
            ("LimbNode", "Skeleton")
        } else {
            ("Null", "Null")
        };
        let attribute = ids.next();
        out.attributes.push(node(
            "NodeAttribute",
            vec![
                Attr::I64(attribute),
                object_name(&bone.name, "NodeAttribute"),
                string(kind),
            ],
            vec![leaf("TypeFlags", string(flags))],
        ));
        let properties = vec![
            enum_property("InheritType", 1),
            int_property("DefaultAttributeIndex", 0),
            vector_property("Lcl Translation", bone.rest.t),
            vector_property("Lcl Rotation", euler(bone.rest.r)),
            vector_property("Lcl Scaling", bone.rest.s),
        ];
        out.models.push(node(
            "Model",
            vec![
                Attr::I64(model),
                object_name(&bone.name, "Model"),
                string(kind),
            ],
            vec![
                leaf("Version", Attr::I32(232)),
                node("Properties70", vec![], properties),
                leaf("Shading", Attr::Bool(true)),
                leaf("Culling", string("CullingOff")),
            ],
        ));
        let parent = bone.parent.map_or(0, |p| model_ids[p]);
        out.connections.push(connect(model, parent));
        out.connections.push(connect(attribute, model));
        let matrix = world.to_cols_array().to_vec();
        pose.push(node(
            "PoseNode",
            vec![],
            vec![
                leaf("Node", Attr::I64(model)),
                leaf("Matrix", Attr::ArrF64(matrix)),
            ],
        ));
    }
    out.poses.push(node(
        "Pose",
        vec![
            Attr::I64(ids.next()),
            object_name("BindPose", "Pose"),
            string("BindPose"),
        ],
        pose,
    ));
    model_ids
}

fn add_clip(skeleton: &Skeleton, clip: &Clip, model_ids: &[i64], ids: &mut Ids, out: &mut Objects) {
    let fps = skeleton.settings.fps;
    let last = ticks(clip.frames.len() - 1, fps);
    let (stack, layer) = (ids.next(), ids.next());
    let range = vec![
        time_property("LocalStart", 0),
        time_property("LocalStop", last),
        time_property("ReferenceStart", 0),
        time_property("ReferenceStop", last),
    ];
    out.stacks.push(node(
        "AnimationStack",
        vec![
            Attr::I64(stack),
            object_name(&clip.name, "AnimStack"),
            string(""),
        ],
        vec![node("Properties70", vec![], range)],
    ));
    // The FBX SDK, and so Unreal, ignores all animation when the layer has no null record at
    // its end. fbxcel only writes that record after children, so the layer must have one.
    // 100 is the default weight.
    let weight = property("Weight", "Number", "", "A", vec![Attr::F64(100.0)]);
    out.layers.push(node(
        "AnimationLayer",
        vec![
            Attr::I64(layer),
            object_name("BaseLayer", "AnimLayer"),
            string(""),
        ],
        vec![node("Properties70", vec![], vec![weight])],
    ));
    out.connections.push(connect(layer, stack));

    for (i, bone) in skeleton.bones.iter().enumerate() {
        let locals = || clip.frames.iter().map(|frame| &frame[i]);
        let channels = [
            ("T", "Lcl Translation", locals().map(|l| l.t).collect()),
            (
                "R",
                "Lcl Rotation",
                euler_track(bone.rest.r, locals().map(|l| l.r)),
            ),
            ("S", "Lcl Scaling", locals().map(|l| l.s).collect()),
        ];
        for (short, target, values) in channels {
            let curve_node = ids.next();
            add_curves(curve_node, short, &values, fps, ids, out);
            out.connections.push(connect(curve_node, layer));
            out.connections
                .push(connect_property(curve_node, model_ids[i], target));
        }
    }
}

fn add_curves(
    curve_node: i64,
    name: &str,
    values: &[DVec3],
    fps: f64,
    ids: &mut Ids,
    out: &mut Objects,
) {
    let first = values[0]; // validated: a clip has at least one frame
    let defaults = COMPONENTS
        .iter()
        .zip(first.to_array())
        .map(|(component, value)| property(component, "Number", "", "A", vec![Attr::F64(value)]))
        .collect();
    out.curve_nodes.push(node(
        "AnimationCurveNode",
        vec![
            Attr::I64(curve_node),
            object_name(name, "AnimCurveNode"),
            string(""),
        ],
        vec![node("Properties70", vec![], defaults)],
    ));
    for (k, component) in COMPONENTS.iter().enumerate() {
        let still = values.iter().all(|v| (v[k] - first[k]).abs() < STILL);
        let keys = if still { 1 } else { values.len() };
        let curve = ids.next();
        let times = (0..keys).map(|frame| ticks(frame, fps)).collect();
        let samples = values[..keys].iter().map(|v| v[k] as f32).collect();
        out.curves.push(node(
            "AnimationCurve",
            vec![Attr::I64(curve), object_name("", "AnimCurve"), string("")],
            vec![
                leaf("Default", Attr::F64(first[k])),
                leaf("KeyVer", Attr::I32(4008)),
                leaf("KeyTime", Attr::ArrI64(times)),
                leaf("KeyValueFloat", Attr::ArrF32(samples)),
                leaf("KeyAttrFlags", Attr::ArrI32(vec![LINEAR_KEY])),
                leaf(
                    "KeyAttrDataFloat",
                    Attr::ArrF32(vec![0.0, 0.0, 9.419_963e-30, 0.0]),
                ),
                leaf("KeyAttrRefCount", Attr::ArrI32(vec![keys as i32])),
            ],
        ));
        out.connections
            .push(connect_property(curve, curve_node, component));
    }
}

// ---------- Document metadata ----------

fn header() -> Node {
    let stamp = [
        ("Version", 1000),
        ("Year", 1970),
        ("Month", 1),
        ("Day", 1),
        ("Hour", 10),
        ("Minute", 0),
        ("Second", 0),
        ("Millisecond", 0),
    ];
    let stamp = stamp.map(|(name, value)| leaf(name, Attr::I32(value)));
    node(
        "FBXHeaderExtension",
        vec![],
        vec![
            leaf("FBXHeaderVersion", Attr::I32(1003)),
            leaf("FBXVersion", Attr::I32(7400)),
            leaf("EncryptionType", Attr::I32(0)),
            node("CreationTimeStamp", vec![], stamp.into()),
            leaf("Creator", string(CREATOR)),
        ],
    )
}

/// FBX time mode of a frame rate. Rates without an exact match, such as 29.97, are custom.
fn time_mode(fps: f64) -> i32 {
    const CUSTOM: i32 = 14;
    [(120.0, 1), (60.0, 3), (30.0, 6), (24.0, 11), (25.0, 10)]
        .into_iter()
        .find(|(rate, _)| (fps - rate).abs() < 1e-6)
        .map_or(CUSTOM, |(_, mode)| mode)
}

fn global_settings(settings: &Settings, last: i64) -> Node {
    let properties = vec![
        int_property("UpAxis", settings.up.0),
        int_property("UpAxisSign", settings.up.1),
        int_property("FrontAxis", settings.front.0),
        int_property("FrontAxisSign", settings.front.1),
        int_property("CoordAxis", settings.coord.0),
        int_property("CoordAxisSign", settings.coord.1),
        int_property("OriginalUpAxis", -1),
        int_property("OriginalUpAxisSign", 1),
        double_property("UnitScaleFactor", settings.unit_cm),
        double_property("OriginalUnitScaleFactor", settings.unit_cm),
        enum_property("TimeMode", time_mode(settings.fps)),
        time_property("TimeSpanStart", 0),
        time_property("TimeSpanStop", last),
        double_property("CustomFrameRate", settings.fps),
    ];
    node(
        "GlobalSettings",
        vec![],
        vec![
            leaf("Version", Attr::I32(1000)),
            node("Properties70", vec![], properties),
        ],
    )
}

fn documents(id: i64, active_take: &str) -> Node {
    let properties = vec![
        property("SourceObject", "object", "", "", vec![]),
        property(
            "ActiveAnimStackName",
            "KString",
            "",
            "",
            vec![string(active_take)],
        ),
    ];
    let document = node(
        "Document",
        vec![Attr::I64(id), string(""), string("Scene")],
        vec![
            node("Properties70", vec![], properties),
            leaf("RootNode", Attr::I64(0)),
        ],
    );
    node(
        "Documents",
        vec![],
        vec![leaf("Count", Attr::I32(1)), document],
    )
}

fn definitions(objects: &Objects) -> Node {
    let counts = [
        ("GlobalSettings", 1),
        ("NodeAttribute", objects.attributes.len()),
        ("Model", objects.models.len()),
        ("Pose", objects.poses.len()),
        ("AnimationStack", objects.stacks.len()),
        ("AnimationLayer", objects.layers.len()),
        ("AnimationCurveNode", objects.curve_nodes.len()),
        ("AnimationCurve", objects.curves.len()),
    ];
    let total: usize = counts.iter().map(|(_, count)| count).sum();
    let mut children = vec![
        leaf("Version", Attr::I32(100)),
        leaf("Count", Attr::I32(total as i32)),
    ];
    children.extend(counts.map(|(kind, count)| {
        node(
            "ObjectType",
            vec![string(kind)],
            vec![leaf("Count", Attr::I32(count as i32))],
        )
    }));
    node("Definitions", vec![], children)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::angle_deg;

    #[test]
    fn euler_matches_fbx_xyz_order() {
        let angles = DVec3::new(20.0, -35.0, 70.0);
        let q = DQuat::from_rotation_z(angles.z.to_radians())
            * DQuat::from_rotation_y(angles.y.to_radians())
            * DQuat::from_rotation_x(angles.x.to_radians());
        assert!(euler(q).distance(angles) < 1e-9);
    }

    #[test]
    fn full_turns_leave_no_jump_in_the_curve() {
        let step = 10.0_f64;
        for axis in [DVec3::X, DVec3::Y, DVec3::Z] {
            let turn: Vec<DQuat> = (0..=72)
                .map(|i| DQuat::from_axis_angle(axis, (i as f64 * step).to_radians()))
                .collect();
            let track = euler_track(DQuat::IDENTITY, turn.iter().copied());
            for (angles, q) in track.iter().zip(&turn) {
                let r = angles.map(f64::to_radians);
                let back = DQuat::from_euler(EulerRot::ZYX, r.z, r.y, r.x);
                assert!(angle_deg(back, *q) < 1e-6);
            }
            for pair in track.windows(2) {
                let jump = (pair[1] - pair[0]).abs().max_element();
                assert!(jump < step + 1e-6, "{axis}: {} -> {}", pair[0], pair[1]);
            }
        }
    }

    #[test]
    fn fractional_rates_are_custom() {
        assert_eq!(time_mode(30.0), 6);
        assert_eq!(time_mode(24.0), 11);
        assert_eq!(time_mode(30_000.0 / 1001.0), 14);
        assert_eq!(time_mode(24_000.0 / 1001.0), 14);
    }
}
