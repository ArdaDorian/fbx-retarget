# Teknik notlar

"Denendi" yazanlar ölçüldü. "Doğrula" yazanlar beklentidir, gerçek dosyada kontrol et.

## Tauri + workspace
- Kök `Cargo.toml` workspace olunca `[profile.release]` oraya taşınır, `src-tauri` içindeki yok sayılır.
- Şablondaki `panic = "abort"` kaldırılmalı: toplu işte tek dosyadaki panic bütün uygulamayı kapatır.
- `target/` köke taşınır: `.gitignore`'a ve Vite'ın `server.watch.ignored` listesine (`**/target/**`, `**/crates/**`) ekle.
- Workspace'e `exclude = ["reference"]` yaz.

## FBX
- **Okuma:** `ufbx` 0.11. `evaluate_transform` ile kare kare yerel dönüşüm alınır; PreRotation/PostRotation çözülmüş gelir. C kodu derler, Windows'ta MSVC gerekir (Tauri zaten istiyor).
- **Yazma:** `fbxcel` 0.9 (`writer`). Düşük seviyelidir, sahne yapısı elle kurulur. Çalışan düzen `fbx_spike/src/main.rs` içindeki `write` fonksiyonunda; güncel hâli `crates/retarget-core/src/fbx/write.rs`.
- Zaman birimi: 1 saniye = 46186158000 tick. (Denendi)
- Nesne adı biçimi: `Ad\0\x01Sınıf`. (Denendi)
- Euler sırası eXYZ: `R = Rz * Ry * Rx`. `glam`'da `EulerRot::ZYX` ile çözülür, `(z, y, x)` döner. (Denendi)
- Eğriye yazmadan önce açıları önceki kareye göre aç (`unwrap`), yoksa 360° sıçrama olur. (Denendi)
- FileId, CreationTime ve footer sabitleri birbirine bağlı, birlikte değiştirme.
- **Take seçimi:** en uzun take güvenilir değil. Denenen With Skin dosyada boş `Take 001` (3,33 sn), asıl `mixamo.com` take'inden (0,97 sn) uzun; spike boş olanı yazıyordu. Çekirdek, hareket içerenlerin en uzununu alır. Hiçbirinde hareket yoksa en uzununu alıp uyarır (tek pozluk dosya geçerlidir). `--take` ile elle seçilir. (Denendi)
- Kare hızı 24, 25, 30, 60, 120'ye tam uymuyorsa (29,97 gibi) `TimeMode` özel (14) yazılır, değer `CustomFrameRate`'e girer. (`ufbx` ile denendi)
- Kemik adı benzersiz olmayabilir; karşılaştırma hiyerarşi yoluyla yapılır.
- Geri okuma testi aynı kütüphaneyle (`ufbx`) yapılır, Unreal'ın dosyayı açacağını kanıtlamaz.
- Çıktıda mesh yok, yalnız iskelet ve animasyon var.
- **Dinlenme duruşu:** `node.local_transform` kullanılıyor. Denenen With Skin Mixamo ve `SKM_Manny` dosyalarında bind pose ile aynı çıktı. `inspect` ikisini karşılaştırır, fark varsa uyarır; o durumda bind pose esas alınmalı, bu henüz yazılmadı.
- **With Skin ↔ Without Skin** (aynı yürüyüş, `compare-rest`): 65 kemiğin hepsi ortak. En büyük açı farkı 1,1° (başparmaklar). Konum farkı bütün kemiklerde 1,54–1,61 cm, yani neredeyse tamamı iskeletin toptan kayması. Şimdilik kabul edildi, **M3'te değerlendirilecek**.

## Koordinatlar
- Mixamo Y-up, cm. Unreal'ın verdiği manken FBX'i farklı eksende olabilir. İki sahneyi önce ortak uzaya çevir, çıktıyı hedef dosyanın ayarlarıyla yaz.
- Yüz yönünü varsayma. İki iskeletin dinlenme duruşunda kalçaların sağ-sol vektöründen hesapla, fark varsa yaw ile hizala.

## Retarget
Kare başına, dünya uzayında, kökten uca:
```
delta  = kaynak_poz * inverse(kaynak_dinlenme)
hedef  = delta * hizalama * hedef_dinlenme
yerel  = inverse(ebeveyn_dünya) * hedef
```
- `hizalama`: hedef uzvun dinlenme yönünü kaynağın dinlenme yönüne çeviren en kısa dönüş (A-pose ↔ T-pose). Uç kemik ebeveyninkini alır, baş hariç.
- En kısa dönüş, uzuv ekseni etrafındaki twist'i belirlemez. Dirsek/diz menteşe eksenini ikinci referans olarak kullan; ön kol ve elde bükülme en olası hata burada.
- Kalça konumu bacak boyu oranıyla ölçeklenir. Diğer kemiklerin ötelemesi hedefin dinlenme değerinde kalır, kaynaktan kopyalanmaz.
- Eşleşmeyen hedef kemik (twist, metacarpal, ara omurga) dinlenme yerel dönüşümünü korur.

## İskelet farkları (gerçek dosyadan doğrula)
| Bölge | Mixamo | UE5 | UE4 |
|---|---|---|---|
| Kök | yok, hareket `Hips`'te | `root` → `pelvis` | `root` → `pelvis` |
| Omurga | `Spine`, `Spine1`, `Spine2` | `spine_01`…`spine_05` | `spine_01`…`spine_03` |
| Boyun | `Neck` | `neck_01`, `neck_02` | `neck_01` |
| Kol | `LeftShoulder`, `LeftArm`, `LeftForeArm`, `LeftHand` | `clavicle_l`, `upperarm_l`, `lowerarm_l`, `hand_l` | aynı |
| Bacak | `LeftUpLeg`, `LeftLeg`, `LeftFoot`, `LeftToeBase` | `thigh_l`, `calf_l`, `foot_l`, `ball_l` | aynı |
| Parmak | `LeftHandIndex1`…`4` (4 uç) | `index_metacarpal_l`, `index_01_l`…`03` | `index_01_l`…`03` |

- UE5 omurgası için başlangıç: Spine→01, Spine1→03, Spine2→05.
- `ik_foot_*` ve `ik_hand_*` kemikleri ilgili ayak ve elin dönüşümünü izlemeli, yoksa Unreal'da IK kullanan karakterlerde ayak ve eller yanlış yere gider.

## Root motion
- Mixamo'da hareket `Hips` üzerinde. Yatay kısım `root`'a taşınır, kalan `pelvis`'te kalır; ikisinin toplamı değişmemeli (test yaz).
- Kipler: yatay (varsayılan), yatay + dikey (zıplama, tırmanma), kapalı (yerinde).

## Ölçümler
- **Uzuv yönü:** kaynak ve hedefte eşleşen kemikten çocuğuna giden vektörler arası açı.
- **Ayak kayması:** ayak yerdeyken (yükseklik ve hız eşiği) yatay kayma, kaynağa göre.
- **Titreme:** ardışık karelerde açısal ivme, kaynağa göre.
- **Gömülme:** ayak ve parmak ucunun zeminin altına indiği en büyük mesafe.
