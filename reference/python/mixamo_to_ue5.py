"""Mixamo animasyonunu UE5 Mannequin iskeletine aktarır (AI yok, saf matematik).

Kullanım:
  blender -b -P mixamo_to_ue5.py -- mixamo_anim.fbx ue_mannequin.fbx cikti.fbx
"""
import sys
import bpy
from mathutils import Matrix

# UE5 kemiği -> Mixamo kemiği (ön ek olmadan)
MAP = {"pelvis": "Hips", "spine_01": "Spine", "spine_03": "Spine1",
       "spine_05": "Spine2", "neck_01": "Neck", "head": "Head"}
# Kemik yönünü ölçmek için "sonraki" kemik (UE5 adı)
CHILD = {}
for s, side in (("l", "Left"), ("r", "Right")):
    for chain in (
        [("clavicle", "Shoulder"), ("upperarm", "Arm"), ("lowerarm", "ForeArm"), ("hand", "Hand")],
        [("thigh", "UpLeg"), ("calf", "Leg"), ("foot", "Foot"), ("ball", "ToeBase")],
    ):
        for i, (ue, mx) in enumerate(chain):
            MAP[f"{ue}_{s}"] = side + mx
            if i + 1 < len(chain):
                CHILD[f"{ue}_{s}"] = f"{chain[i + 1][0]}_{s}"
    for f in ("thumb", "index", "middle", "ring", "pinky"):
        for n in (1, 2, 3):
            MAP[f"{f}_0{n}_{s}"] = f"{side}Hand{f.title()}{n}"
            if n < 3:
                CHILD[f"{f}_0{n}_{s}"] = f"{f}_0{n + 1}_{s}"
    CHILD[f"hand_{s}"] = f"middle_01_{s}"


def import_armature(path):
    before = set(bpy.data.objects)
    bpy.ops.import_scene.fbx(filepath=path)
    new = [o for o in bpy.data.objects if o not in before]
    arms = [o for o in new if o.type == "ARMATURE"]
    if not arms:
        sys.exit(f"İskelet bulunamadı: {path}")
    return arms[0], new


def head_world(arm, name):
    return arm.matrix_world @ arm.data.bones[name].head_local


def rest_rot(arm, name):
    return (arm.matrix_world @ arm.data.bones[name].matrix_local).to_quaternion()


def retarget(src, tgt):
    names = {b.name.split(":")[-1]: b.name for b in src.data.bones}
    pairs = {t: names[s] for t, s in MAP.items() if t in tgt.data.bones and s in names}
    missing = sorted(set(MAP) - set(pairs))
    print(f"Eşleşen kemik: {len(pairs)}/{len(MAP)}; eşleşmeyen: {missing}")
    if "pelvis" not in pairs:
        sys.exit("pelvis/Hips eşleşmedi, dosyaları kontrol et.")

    # Rest pose farkı (Mixamo T-pose, UE5 A-pose): hedef uzvu kaynağın yönüne çevir
    align = {}
    for t, s in pairs.items():
        c = CHILD.get(t)
        if c in pairs:
            d_tgt = head_world(tgt, c) - head_world(tgt, t)
            d_src = head_world(src, pairs[c]) - head_world(src, s)
            align[t] = d_tgt.rotation_difference(d_src)
    for t in pairs:  # uç kemikler (parmak ucu vb.) ebeveynin düzeltmesini alır
        if t not in align:
            p = tgt.data.bones[t].parent
            if p and p.name in align and t != "head":
                align[t] = align[p.name]

    action = src.animation_data and src.animation_data.action
    if not action:
        sys.exit("Kaynak dosyada animasyon yok.")
    start, end = (int(round(v)) for v in action.frame_range)
    scene = bpy.context.scene
    scene.frame_start, scene.frame_end = start, end

    # Kalça hareketini bacak boyuna göre ölçekle
    floor_src = min(head_world(src, b.name).z for b in src.data.bones)
    floor_tgt = min(head_world(tgt, b.name).z for b in tgt.data.bones if b.name in pairs)
    hip_src = head_world(src, pairs["pelvis"])
    hip_tgt = head_world(tgt, "pelvis")
    scale = (hip_tgt.z - floor_tgt) / (hip_src.z - floor_src)

    order = sorted(tgt.pose.bones, key=lambda b: len(b.parent_recursive))
    tgt.animation_data_clear()
    for pb in tgt.pose.bones:
        pb.rotation_mode = "QUATERNION"
        pb.matrix_basis = Matrix()
    to_tgt = tgt.matrix_world.inverted()
    obj_rot = tgt.matrix_world.to_quaternion()

    for frame in range(start, end + 1):
        scene.frame_set(frame)
        world = {}  # bu karedeki hedef poz (armature uzayı)
        for pb in order:
            bone, parent = pb.bone, pb.parent
            if parent:
                rest_local = parent.bone.matrix_local.inverted() @ bone.matrix_local
                base = world[parent.name] @ rest_local
            else:
                base = bone.matrix_local.copy()
            basis = Matrix()
            if pb.name in pairs:
                s = pairs[pb.name]
                posed = (src.matrix_world @ src.pose.bones[s].matrix).to_quaternion()
                delta = posed @ rest_rot(src, s).inverted()
                want = delta @ align.get(pb.name, delta.__class__()) @ rest_rot(tgt, pb.name)
                rot = obj_rot.inverted() @ want
                basis = (base.to_quaternion().inverted() @ rot).to_matrix().to_4x4()
                if pb.name == "pelvis":
                    move = src.matrix_world @ src.pose.bones[s].head - hip_src
                    pos = to_tgt @ (hip_tgt + move * scale)
                    basis.translation = base.inverted() @ pos
            world[pb.name] = base @ basis
            pb.matrix_basis = basis
            if pb.name in pairs:
                pb.keyframe_insert("rotation_quaternion", frame=frame)
                if pb.name == "pelvis":
                    pb.keyframe_insert("location", frame=frame)
    return pairs


def main():
    src_path, tgt_path, out_path = sys.argv[sys.argv.index("--") + 1:]
    bpy.ops.wm.read_factory_settings(use_empty=True)
    src, _ = import_armature(src_path)
    tgt, tgt_objs = import_armature(tgt_path)
    retarget(src, tgt)

    bpy.ops.object.select_all(action="DESELECT")
    for o in tgt_objs:
        o.select_set(True)
    bpy.context.view_layer.objects.active = tgt
    tgt.name = "Armature"  # UE fazladan kök kemik eklemesin
    bpy.ops.export_scene.fbx(filepath=out_path, use_selection=True, add_leaf_bones=False,
                             object_types={"ARMATURE", "MESH"}, bake_anim=True,
                             bake_anim_use_all_actions=False, bake_anim_use_nla_strips=False,
                             bake_anim_simplify_factor=0.0)
    print("Yazıldı:", out_path)


if __name__ == "__main__":
    main()
