# fbx_spike

FBX'ten iskelet ve animasyonu okur, sıfırdan FBX 7.4 olarak yazar, geri okuyup karşılaştırır.
Çıktıda model (mesh) yoktur, yalnızca iskelet ve animasyon vardır.

    cargo run --release -- girdi.fbx cikti.fbx

## Unreal testi
1. Mixamo'dan With Skin indirilen orijinal FBX'i içe aktar (Skeletal Mesh ve Skeleton oluşur).
2. `cikti.fbx` dosyasını içe aktar, Skeleton olarak 1. adımdaki iskeleti seç.
3. Animasyonu orijinaliyle karşılaştır: hareket, boyut, yön ve süre aynı olmalı.
