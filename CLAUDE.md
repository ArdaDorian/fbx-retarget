# FBX Retarget

Mixamo animasyonlarını toplu halde Unreal mankenine (UE5, UE4) çeviren, lokal çalışan, açık kaynak masaüstü aracı.
Tauri 2 + React + TypeScript arayüz, Rust çekirdek. Hedef platform önce Windows.

**Neden var:** Bugün kullanılan ücretsiz dönüştürücü dosyaları tek tek çeviriyor; toplu çeviri ve Unreal/Blender'a doğrudan gönderme abonelik istiyor. Bu araçta ikisi de ücretsiz, hesapsız ve limitsiz.

Önce oku: `docs/DESIGN.md` (ürün, akış, yol haritası). FBX veya retarget koduna dokunmadan önce: `docs/TECH-NOTES.md`.

## Durum
- M0 ve M1'in kodu yazıldı: `retarget-core` FBX okur, yazar, karşılaştırır. **DUR noktasında: çıktı Unreal'da henüz denenmedi**, denenmeden M2'ye geçme.
- `reference/fbx_spike`: çekirdeğin çıktığı deneme. Take seçimi hatalıdır (boş take'i alabiliyor), düzeltilmişi çekirdekte.
- `reference/python/mixamo_to_ue5.py`: retarget matematiğinin çalışan Blender taslağı. Yalnız yapay iskeletlerle denendi.
- `reference/` salt okunur örnektir. Oradan taşı, ama orayı değiştirme ve derlemeye katma.

## Yapı
```
src/                  React arayüz
src-tauri/            Tauri kabuğu: ince komutlar, iş mantığı YOK
crates/retarget-core/ FBX oku/yaz, profil, eşleştirme, retarget, ölçüm. Tauri'ye bağımlı DEĞİL
crates/retarget-cli/  Çekirdeği terminalden çalıştırır, testler ve hata ayıklama için
profiles/             İskelet profilleri (JSON)
test-data/            Kullanıcının FBX'leri, git'e girmez
```

## Komutlar
- Uygulama: `npm run tauri dev`
- Test: `cargo test --workspace`
- Kontrol: `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --check`, `npm run build`

Bir işi bitti saymadan önce test ve kontrol komutlarını çalıştır, sonucu olduğu gibi bildir.

## Değişmez kurallar
1. **Python süreci yok.** Uygulama Python, Blender veya sidecar gerektirmez. Python yalnız Unreal/Blender'ın kendi içinde çalışan kısa gönderme script'lerinde kullanılır.
2. **Retarget hesabı matematiktir.** Kare kare rotasyonu hiçbir model üretmez.
3. **v0.1'de AI yok.** v0.2 ve v0.3 işlerini, istenmedikçe, altyapısı dahil yapma.
4. **Tamamen lokal.** Hesap, telemetri veya internet isteği yok.
5. **Lisans GPL-3.0-or-later.** Eklenen her bağımlılık GPL ile uyumlu olmalı.
6. **Mixamo ve Epic dosyaları repoya girmez.** Model, animasyon veya bunlardan çıkarılmış duruş verisi commit edilmez. Profillerde yalnız kemik adları ve roller bulunur.
7. **Mixamo verisi AI eğitiminde ve AI testinde kullanılmaz.** Adobe'nin şartları yasaklıyor.
8. **Kullanıcının dosyasının üzerine yazma.** Çıktı ayrı klasöre gider.

## Çalışma biçimi
- Kullanıcı söyleyene kadar commit, push ve remote ekleme yok.
- Kullanıcıyla Türkçe konuş. Kod, yorum, commit ve README İngilizce.
- Aynı anda tek aşama (`docs/DESIGN.md`, Yol haritası). Aşama başında kısa plan sun, onay al.
- **DUR** işaretli noktalarda kullanıcı Unreal'da denemeden devam etme. Unreal'ı sen çalıştıramazsın, denenmemiş şeye "çalışıyor" deme.
- Yeni bağımlılık eklemeden önce nedenini tek cümleyle yaz.
- Çekirdek hataları tipli olsun (`thiserror`). Kullanıcı dosyası işleyen yolda `unwrap`/`expect` kullanma.
- Kemik adı veya FBX davranışı tahmin etme, `test-data/` içindeki gerçek dosyadan oku.
