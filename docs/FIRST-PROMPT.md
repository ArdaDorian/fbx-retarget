Bu klasörde yeni oluşturulmuş bir Tauri 2 + React + TypeScript projesi var. Önce CLAUDE.md, docs/DESIGN.md, docs/TECH-NOTES.md ve reference/ altındaki iki örneği oku.

Derdimiz şu: Mixamo animasyonlarını Unreal mankenine çeviren ücretsiz araç dosyaları tek tek çeviriyor; toplu çeviri ve Unreal'a doğrudan gönderme için abonelik istiyor. Bunun açık kaynak, lokal ve limitsiz olanını yapıyoruz. Çekirdek Rust olacak; daha önce Tauri ile Python'ı birleştirirken çok sıkıntı yaşadım, o yola girmiyoruz.

Bu oturumda yalnızca M0 ve M1'i yap:
1. Projeyi CLAUDE.md'deki yapıya çevir (workspace, retarget-core, retarget-cli).
2. reference/fbx_spike'ı modüllere ayırarak retarget-core'a taşı ve testlerini yaz.
3. test-data/ içinde FBX varsa CLI ile inspect ve roundtrip çalıştır, With Skin ve Without Skin dosyalarının dinlenme duruşlarını karşılaştır.

Koda başlamadan önce kısa bir plan göster. Belgelerde hatalı veya eksik bulduğun bir şey varsa planda söyle.
M1 bitince dur ve Unreal'da tam olarak neyi denemem gerektiğini adım adım yaz.
