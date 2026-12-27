//! Deneme: FBX oku -> iskelet + animasyonu sıfırdan FBX 7.4 olarak yaz -> tekrar oku ve karşılaştır.
use fbxcel::{low::{FbxVersion, v7400::ArrayAttributeEncoding}, writer::v7400::binary::{FbxFooter, Writer}};
use glam::{DMat4, DQuat, DVec3, EulerRot};
use std::{collections::HashMap, error::Error, fs::File, io::{BufWriter, Seek, Write}};

type Res<T> = Result<T, Box<dyn Error>>;
const TICKS: f64 = 46_186_158_000.0; // FBX zaman birimi: saniyedeki tick
const FILE_ID: [u8; 16] = *b"\x28\xb3\x2a\xeb\xb6\x24\xcc\xc2\xbf\xc8\xb0\x2a\xa9\x2b\xfc\xf1";
const FOOT_ID: [u8; 16] = *b"\xfa\xbc\xab\x09\xd0\xc8\xd4\x66\xb1\x76\xfb\x83\x1c\xf7\x26\x7e";
const TIME_ID: &str = "1970-01-01 10:00:00:000";

// ---------- Ortak veri modeli ----------
#[derive(Clone, Copy)]
struct Trs { t: DVec3, r: DQuat, s: DVec3 }
impl Trs { fn mat(&self) -> DMat4 { DMat4::from_scale_rotation_translation(self.s, self.r, self.t) } }
struct Bone { name: String, parent: Option<usize>, is_bone: bool, rest: Trs }
struct Clip { name: String, fps: f64, frames: Vec<Vec<Trs>> }
struct Settings { up: (i32, i32), front: (i32, i32), coord: (i32, i32), unit_cm: f64 }
struct Doc { settings: Settings, bones: Vec<Bone>, clip: Clip }

// ---------- Okuma (ufbx) ----------
fn conv(t: &ufbx::Transform) -> Trs {
    Trs { t: DVec3::new(t.translation.x, t.translation.y, t.translation.z),
          r: DQuat::from_xyzw(t.rotation.x, t.rotation.y, t.rotation.z, t.rotation.w).normalize(),
          s: DVec3::new(t.scale.x, t.scale.y, t.scale.z) }
}
fn read(path: &str) -> Res<Doc> {
    let scene = ufbx::load_file(path, ufbx::LoadOpts::default()).map_err(|e| format!("{path}: {}", e.description))?;
    // kemikler ve onların üst düğümleri
    let mut keep = vec![false; scene.nodes.len()];
    for n in &scene.nodes {
        if n.bone.is_some() {
            let mut cur: Option<&ufbx::Node> = Some(n);
            while let Some(c) = cur { if c.is_root { break; } keep[c.element.typed_id as usize] = true; cur = c.parent.as_deref(); }
        }
    }
    let (mut idx, mut bones, mut src) = (HashMap::new(), vec![], vec![]);
    for n in &scene.nodes { // ufbx düğümleri derinliğe göre sıralar: ebeveyn önce gelir
        if !keep[n.element.typed_id as usize] { continue; }
        let parent = n.parent.as_ref().and_then(|p| idx.get(&p.element.typed_id).copied());
        idx.insert(n.element.typed_id, bones.len());
        bones.push(Bone { name: n.element.name.to_string(), parent, is_bone: n.bone.is_some(), rest: conv(&n.local_transform) });
        src.push(n);
    }
    if bones.is_empty() { return Err(format!("{path}: iskelet yok").into()); }
    // en uzun klibi al (bazı dosyalarda boş "take" bulunuyor)
    let stack = scene.anim_stacks.iter().max_by(|a, b| (a.time_end - a.time_begin).total_cmp(&(b.time_end - b.time_begin))).ok_or("animasyon yok")?;
    let fps = if scene.settings.frames_per_second > 0.0 { scene.settings.frames_per_second } else { 30.0 };
    let n = ((stack.time_end - stack.time_begin) * fps).round() as usize + 1;
    let frames = (0..n).map(|f| { let t = stack.time_begin + f as f64 / fps;
        src.iter().map(|nd| conv(&ufbx::evaluate_transform(&stack.anim, nd, t))).collect() }).collect();
    let ax = |a: ufbx::CoordinateAxis| { let v = a as i32; if v >= 6 { (1, 1) } else { (v / 2, if v % 2 == 0 { 1 } else { -1 }) } };
    let a = &scene.settings.axes;
    Ok(Doc { settings: Settings { up: ax(a.up), front: ax(a.front), coord: ax(a.right), unit_cm: scene.settings.unit_meters * 100.0 },
             bones, clip: Clip { name: stack.element.name.to_string(), fps, frames } })
}

// ---------- Yazma (fbxcel) ----------
enum A { B(bool), I(i32), L(i64), F(f64), S(String), Bin(Vec<u8>), AI(Vec<i32>), AL(Vec<i64>), AF(Vec<f32>), AD(Vec<f64>) }
struct N { name: &'static str, at: Vec<A>, ch: Vec<N> }
fn n(name: &'static str, at: Vec<A>, ch: Vec<N>) -> N { N { name, at, ch } }
fn s(x: &str) -> A { A::S(x.into()) }
fn cls(name: &str, class: &str) -> A { A::S(format!("{name}\u{0}\u{1}{class}")) }
fn p(name: &str, ty: &str, label: &str, flags: &str, v: Vec<A>) -> N { let mut at = vec![s(name), s(ty), s(label), s(flags)]; at.extend(v); n("P", at, vec![]) }
fn pv(name: &str, v: DVec3) -> N { p(name, name, "", "A", vec![A::F(v.x), A::F(v.y), A::F(v.z)]) }
fn pi(name: &str, v: i32) -> N { p(name, "int", "Integer", "", vec![A::I(v)]) }
fn pt(name: &str, v: i64) -> N { p(name, "KTime", "Time", "", vec![A::L(v)]) }
fn emit<W: Write + Seek>(w: &mut Writer<W>, nd: &N) -> Res<()> {
    let z = Some(ArrayAttributeEncoding::Zlib);
    let mut a = w.new_node(nd.name)?;
    for x in &nd.at { match x {
        A::B(v) => a.append_bool(*v)?, A::I(v) => a.append_i32(*v)?, A::L(v) => a.append_i64(*v)?, A::F(v) => a.append_f64(*v)?,
        A::S(v) => a.append_string_direct(v)?, A::Bin(v) => a.append_binary_direct(v)?,
        A::AI(v) => a.append_arr_i32_from_iter(z, v.iter().copied())?, A::AL(v) => a.append_arr_i64_from_iter(z, v.iter().copied())?,
        A::AF(v) => a.append_arr_f32_from_iter(z, v.iter().copied())?, A::AD(v) => a.append_arr_f64_from_iter(z, v.iter().copied())?,
    } }
    for c in &nd.ch { emit(w, c)?; }
    w.close_node()?; Ok(())
}
/// FBX eXYZ sırası: R = Rz * Ry * Rx (derece)
fn euler(q: DQuat) -> DVec3 { let (z, y, x) = q.to_euler(EulerRot::ZYX); DVec3::new(x.to_degrees(), y.to_degrees(), z.to_degrees()) }
/// Önceki kareye en yakın eşdeğer açıyı seç ki eğride 360 derecelik sıçrama olmasın
fn unwrap(prev: DVec3, e: DVec3) -> DVec3 {
    let near = |v: DVec3| v - ((v - prev) / 360.0).round() * 360.0;
    let (a, b) = (near(e), near(DVec3::new(e.x + 180.0, 180.0 - e.y, e.z + 180.0)));
    if (a - prev).length_squared() <= (b - prev).length_squared() { a } else { b }
}
fn write(doc: &Doc, path: &str) -> Res<()> {
    let mut next = 1_000_000i64; let mut id = || { next += 1; next };
    let (doc_id, stack, layer, pose) = (id(), id(), id(), id());
    let ticks = |f: usize| (f as f64 / doc.clip.fps * TICKS).round() as i64;
    let last = ticks(doc.clip.frames.len() - 1);
    let (mut attrs, mut models, mut curve_nodes, mut curves, mut conns, mut pose_nodes) = (vec![], vec![], vec![], vec![], vec![], vec![]);
    let oo = |c: i64, pa: i64| n("C", vec![s("OO"), A::L(c), A::L(pa)], vec![]);
    let op = |c: i64, pa: i64, pr: &str| n("C", vec![s("OP"), A::L(c), A::L(pa), s(pr)], vec![]);
    let ids: Vec<i64> = doc.bones.iter().map(|_| id()).collect();
    let mut world: Vec<DMat4> = vec![];
    conns.push(oo(layer, stack));
    for (i, b) in doc.bones.iter().enumerate() {
        let w = b.parent.map_or(DMat4::IDENTITY, |q| world[q]) * b.rest.mat(); world.push(w);
        let ty = if b.is_bone { "LimbNode" } else { "Null" };
        let at = id();
        attrs.push(n("NodeAttribute", vec![A::L(at), cls(&b.name, "NodeAttribute"), s(ty)], vec![n("TypeFlags", vec![s(if b.is_bone { "Skeleton" } else { "Null" })], vec![])]));
        models.push(n("Model", vec![A::L(ids[i]), cls(&b.name, "Model"), s(ty)], vec![
            n("Version", vec![A::I(232)], vec![]),
            n("Properties70", vec![], vec![p("InheritType", "enum", "", "", vec![A::I(1)]), pi("DefaultAttributeIndex", 0),
                pv("Lcl Translation", b.rest.t), pv("Lcl Rotation", euler(b.rest.r)), pv("Lcl Scaling", b.rest.s)]),
            n("Shading", vec![A::B(true)], vec![]), n("Culling", vec![s("CullingOff")], vec![])]));
        conns.push(oo(ids[i], b.parent.map_or(0, |q| ids[q]))); conns.push(oo(at, ids[i]));
        pose_nodes.push(n("PoseNode", vec![], vec![n("Node", vec![A::L(ids[i])], vec![]), n("Matrix", vec![A::AD(w.to_cols_array().to_vec())], vec![])]));
        let mut prev = euler(b.rest.r);
        let rot: Vec<DVec3> = doc.clip.frames.iter().map(|f| { prev = unwrap(prev, euler(f[i].r)); prev }).collect();
        let tr: Vec<DVec3> = doc.clip.frames.iter().map(|f| f[i].t).collect();
        let sc: Vec<DVec3> = doc.clip.frames.iter().map(|f| f[i].s).collect();
        for (short, prop, vals) in [("T", "Lcl Translation", tr), ("R", "Lcl Rotation", rot), ("S", "Lcl Scaling", sc)] {
            let cn = id();
            curve_nodes.push(n("AnimationCurveNode", vec![A::L(cn), cls(short, "AnimCurveNode"), s("")], vec![n("Properties70", vec![],
                (0..3).map(|k| p(["d|X", "d|Y", "d|Z"][k], "Number", "", "A", vec![A::F(vals[0][k])])).collect())]));
            conns.push(oo(cn, layer)); conns.push(op(cn, ids[i], prop));
            for k in 0..3 {
                // hareketsiz kanal: tek anahtar yeter
                let still = vals.iter().all(|v| (v[k] - vals[0][k]).abs() < 1e-9);
                let cnt = if still { 1 } else { vals.len() };
                let c = id();
                curves.push(n("AnimationCurve", vec![A::L(c), cls("", "AnimCurve"), s("")], vec![
                    n("Default", vec![A::F(vals[0][k])], vec![]), n("KeyVer", vec![A::I(4008)], vec![]),
                    n("KeyTime", vec![A::AL((0..cnt).map(ticks).collect())], vec![]),
                    n("KeyValueFloat", vec![A::AF(vals[..cnt].iter().map(|v| v[k] as f32).collect())], vec![]),
                    n("KeyAttrFlags", vec![A::AI(vec![24836])], vec![]), // doğrusal
                    n("KeyAttrDataFloat", vec![A::AF(vec![0.0, 0.0, 9.419963346924634e-30, 0.0])], vec![]),
                    n("KeyAttrRefCount", vec![A::AI(vec![cnt as i32])], vec![])]));
                conns.push(op(c, cn, ["d|X", "d|Y", "d|Z"][k]));
            }
        }
    }
    let count = |ty: &str, c: usize| n("ObjectType", vec![s(ty)], vec![n("Count", vec![A::I(c as i32)], vec![])]);
    let defs = vec![("GlobalSettings", 1), ("NodeAttribute", attrs.len()), ("Model", models.len()), ("Pose", 1), ("AnimationStack", 1), ("AnimationLayer", 1),
        ("AnimationCurveNode", curve_nodes.len()), ("AnimationCurve", curves.len())];
    let mut defch = vec![n("Version", vec![A::I(100)], vec![]), n("Count", vec![A::I(defs.iter().map(|d| d.1).sum::<usize>() as i32)], vec![])];
    defch.extend(defs.iter().map(|d| count(d.0, d.1)));
    let mut objects = attrs; objects.extend(models);
    let mut pch = vec![n("Type", vec![s("BindPose")], vec![]), n("Version", vec![A::I(100)], vec![]), n("NbPoseNodes", vec![A::I(pose_nodes.len() as i32)], vec![])];
    pch.extend(pose_nodes);
    objects.push(n("Pose", vec![A::L(pose), cls("BindPose", "Pose"), s("BindPose")], pch));
    objects.push(n("AnimationStack", vec![A::L(stack), cls(&doc.clip.name, "AnimStack"), s("")], vec![n("Properties70", vec![],
        vec![pt("LocalStart", 0), pt("LocalStop", last), pt("ReferenceStart", 0), pt("ReferenceStop", last)])]));
    objects.push(n("AnimationLayer", vec![A::L(layer), cls("BaseLayer", "AnimLayer"), s("")], vec![]));
    objects.extend(curve_nodes); objects.extend(curves);
    let g = &doc.settings;
    let time_mode = match doc.clip.fps.round() as i32 { 120 => 1, 60 => 3, 30 => 6, 24 => 11, 25 => 10, _ => 14 };
    let top = vec![
        n("FBXHeaderExtension", vec![], vec![n("FBXHeaderVersion", vec![A::I(1003)], vec![]), n("FBXVersion", vec![A::I(7400)], vec![]), n("EncryptionType", vec![A::I(0)], vec![]),
            n("CreationTimeStamp", vec![], [("Version", 1000), ("Year", 1970), ("Month", 1), ("Day", 1), ("Hour", 10), ("Minute", 0), ("Second", 0), ("Millisecond", 0)].iter().map(|x| n(x.0, vec![A::I(x.1)], vec![])).collect()),
            n("Creator", vec![s("fbx_spike 0.1")], vec![])]),
        n("FileId", vec![A::Bin(FILE_ID.to_vec())], vec![]), n("CreationTime", vec![s(TIME_ID)], vec![]), n("Creator", vec![s("fbx_spike 0.1")], vec![]),
        n("GlobalSettings", vec![], vec![n("Version", vec![A::I(1000)], vec![]), n("Properties70", vec![], vec![
            pi("UpAxis", g.up.0), pi("UpAxisSign", g.up.1), pi("FrontAxis", g.front.0), pi("FrontAxisSign", g.front.1), pi("CoordAxis", g.coord.0), pi("CoordAxisSign", g.coord.1),
            pi("OriginalUpAxis", -1), pi("OriginalUpAxisSign", 1),
            p("UnitScaleFactor", "double", "Number", "", vec![A::F(g.unit_cm)]), p("OriginalUnitScaleFactor", "double", "Number", "", vec![A::F(g.unit_cm)]),
            p("TimeMode", "enum", "", "", vec![A::I(time_mode)]), pt("TimeSpanStart", 0), pt("TimeSpanStop", last), p("CustomFrameRate", "double", "Number", "", vec![A::F(doc.clip.fps)])])]),
        n("Documents", vec![], vec![n("Count", vec![A::I(1)], vec![]), n("Document", vec![A::L(doc_id), s(""), s("Scene")], vec![
            n("Properties70", vec![], vec![p("SourceObject", "object", "", "", vec![]), p("ActiveAnimStackName", "KString", "", "", vec![s(&doc.clip.name)])]), n("RootNode", vec![A::L(0)], vec![])])]),
        n("References", vec![], vec![]), n("Definitions", vec![], defch), n("Objects", vec![], objects), n("Connections", vec![], conns),
        n("Takes", vec![], vec![n("Current", vec![s(&doc.clip.name)], vec![]), n("Take", vec![s(&doc.clip.name)], vec![
            n("FileName", vec![s("clip.tak")], vec![]), n("LocalTime", vec![A::L(0), A::L(last)], vec![]), n("ReferenceTime", vec![A::L(0), A::L(last)], vec![])])]),
    ];
    let mut w = Writer::new(BufWriter::new(File::create(path)?), FbxVersion::V7_4)?;
    for t in &top { emit(&mut w, t)?; }
    w.finalize_and_flush(&FbxFooter { unknown1: Some(&FOOT_ID), ..Default::default() })?;
    Ok(())
}

// ---------- Karşılaştırma ----------
fn worlds(d: &Doc, f: &[Trs]) -> Vec<DMat4> { let mut w: Vec<DMat4> = vec![]; for (b, t) in d.bones.iter().zip(f) { w.push(b.parent.map_or(DMat4::IDENTITY, |q| w[q]) * t.mat()); } w }
fn compare(a: &Doc, b: &Doc) -> Res<()> {
    if a.bones.len() != b.bones.len() { return Err(format!("kemik sayısı farklı: {} / {}", a.bones.len(), b.bones.len()).into()); }
    let map: HashMap<_, _> = b.bones.iter().enumerate().map(|(i, x)| (x.name.as_str(), i)).collect();
    let par = |d: &Doc, i: usize| d.bones[i].parent.map(|q| d.bones[q].name.clone());
    for i in 0..a.bones.len() { let j = *map.get(a.bones[i].name.as_str()).ok_or("kemik adı kayıp")?; if par(a, i) != par(b, j) { return Err("hiyerarşi farklı".into()); } }
    if a.clip.frames.len() != b.clip.frames.len() { return Err(format!("kare sayısı farklı: {} / {}", a.clip.frames.len(), b.clip.frames.len()).into()); }
    let (mut pos, mut ang) = (0f64, 0f64);
    for (fa, fb) in a.clip.frames.iter().zip(&b.clip.frames) { let (wa, wb) = (worlds(a, fa), worlds(b, fb));
        for i in 0..wa.len() { let j = map[a.bones[i].name.as_str()];
            pos = pos.max((wa[i].w_axis - wb[j].w_axis).length());
            let (qa, qb) = (wa[i].to_scale_rotation_translation().1, wb[j].to_scale_rotation_translation().1);
            ang = ang.max(2.0 * (qa.inverse() * qb).xyz().length().min(1.0).asin().to_degrees()); } }
    let rest = a.bones.iter().map(|x| { let y = &b.bones[map[x.name.as_str()]]; (x.rest.t - y.rest.t).length() + 2.0 * (x.rest.r.inverse() * y.rest.r).xyz().length() }).fold(0.0, f64::max);
    println!("  en büyük fark: konum {:.5} birim, açı {:.5} derece, duruş {:.6}", pos, ang, rest);
    if pos > 0.01 || ang > 0.05 { return Err("fark tolerans dışında".into()); }
    Ok(())
}
fn main() -> Res<()> {
    let a: Vec<String> = std::env::args().collect();
    if a.len() != 3 { return Err("kullanım: fbx_spike girdi.fbx cikti.fbx".into()); }
    let d = read(&a[1])?;
    let g = &d.settings;
    println!("{}: {} kemik, {} kare, {} fps, klip '{}', birim {} cm, up {:?} front {:?} right {:?}", a[1], d.bones.len(), d.clip.frames.len(), d.clip.fps, d.clip.name, g.unit_cm, g.up, g.front, g.coord);
    write(&d, &a[2])?;
    compare(&d, &read(&a[2])?)?;
    println!("  TAMAM -> {}", a[2]);
    Ok(())
}
