# Tasarım

## Kapsam
- **v0.1:** toplu Mixamo → UE5 ve UE4 çevirisi, root motion, Unreal'a ve Blender'a gönderme, sürükle-bırak pencere. AI yok.
- **v0.2:** 3D önizleme (three.js), kemik yapısını tanıyan AI modeli, Mixamo dışındaki insansı rig'ler.
- **v0.3:** MCP server (`rmcp`), komuta göre düzelten AI, ayak teması modeli.
- **Sonra:** Unity, yaratık rig'leri.
- **Kapsam dışı:** auto-rig, skin ağırlığı boyama, animasyon üretme.

## Profil
Kod hiçbir iskelete özel değildir. Her iskelet, kemik adlarını ortak rollere bağlayan bir JSON'dur. Çift başına harita yazılmaz: kaynak → rol → hedef.

```json
{
  "id": "mixamo",
  "name": "Mixamo",
  "strip_prefix": ["^mixamorig\\d*:"],
  "roles": { "hips": "Hips", "upper_arm.L": "LeftArm" },
  "required": ["hips", "head", "upper_arm.L"]
}
```

Hedef mankenin duruşu ve oranları profilde DEĞİLDİR. Kullanıcı `SKM_Manny` FBX'ini Unreal'dan bir kez verir, uygulama okuyup kullanıcının uygulama veri klasöründe saklar.

## Ürün akışı
1. Klasör ve hedef iskelet seçilir.
2. Profil **her zaman** denetlenir: ön ek temizlenir; ad, hiyerarşi ve zorunlu kemikler karşılaştırılır.
3. Uyuyorsa retarget.
4. Uymuyorsa: v0.1'de anlaşılır hata ve eksik kemik listesi. v0.2'de kullanıcı izniyle AI, izin yoksa elle eşleştirme; kullanıcı onaylayınca yeni profil kaydedilir.
5. Sonuç ölçülür: uzuv yönü hatası, ayak kayması, titreme, yere gömülme.
6. Gönderilir veya çıktı klasöründe kalır.

Toplu işte dosyalar iskelete göre gruplanır; soru dosya başına değil iskelet başına sorulur. Bozuk bir dosya diğerlerini durdurmaz, sonunda rapor çıkar.

## Yol haritası (v0.1)
Sayılar başlangıç önerisidir, ilk ölçümlerden sonra kullanıcıyla güncellenir.

### M0 · İskelet proje
Cargo workspace, crate'ler, LICENSE (GPL-3.0), .gitignore. CI (Windows), repo GitHub'a çıkarken eklenir.
**Bitti:** kontrol komutları temiz, pencere açılıyor.

### M1 · FBX oku/yaz
`fbx_spike` çekirdeğe modüllere ayrılarak taşınır. Kod içinde üretilen küçük iskeletle birim testleri yazılır (repoya FBX girmez).
CLI: `retarget-cli roundtrip in.fbx out.fbx [--take "ad"] [--force]`, `retarget-cli inspect in.fbx`, `retarget-cli compare-rest a.fbx b.fbx`.
**Bitti:** geri okumada konum farkı ≤ 0,01 birim, açı farkı ≤ 0,05°.
**DUR:** kullanıcı çıktıyı Unreal'da orijinal Mixamo iskeletine alıp karşılaştırır. Unreal açmazsa önce bunu çöz.

### M2 · Profiller
Mixamo, UE5, UE4 profilleri; yükleme, denetim, otomatik tanıma.
**Bitti:** `test-data` dosyalarında zorunlu kemiklerin tamamı eşleşir, eksik kemikte anlaşılır hata çıkar.

### M3 · Tek dosya retarget
Duruş düzeltme, rotasyon aktarma, root motion, IK kemikleri, ölçüm.
**Bitti:** uzuv yönü hatası ortalama < 5°, root motion `root` kemiğinde.
**DUR:** kullanıcı Unreal'da Manny üzerinde dener. Omuz, el ve ayaklara özellikle bakılır.

### M4 · Toplu çeviri ve arayüz
Klasör veya dosya sürükle-bırak, paralel işleme, ilerleme, iptal, sonuç raporu.
**Bitti:** 50 dosya tek işlemde; içindeki bozuk dosya diğerlerini durdurmaz, arayüz donmaz.

### M5 · Gönderme
Unreal: Python Remote Execution protokolü Rust'tan konuşulur, FBX'ler seçilen Skeleton ile içe aktarılır. Blender: küçük eklenti (GPL). Bağlantı yoksa ne yapılacağı ekranda yazar.
**DUR:** kullanıcı açık Unreal projesiyle dener.

### M6 · Yayın
Windows kurulum dosyası, İngilizce README, demo videosu.
**Bitti:** yeni kullanıcı kurulumdan ilk toplu çeviriye 5 dakikada ulaşır.
