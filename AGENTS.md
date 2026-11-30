# law-of-demeter

Java ve desteklenen Rust kaynaklarında Law of Demeter ihlallerini bulan Rust aracı. Kural [README](README.md)'de, beklenen davranış [senaryolarda](SCENARIOS.md), yapılacaklar [karar listesinde](decision.md) durur. Rust'ın mevcut sınırları [CLI belgesinde](docs/rust-cli.md) açıklanır.

Önce bu üç belgeyi oku. Sıradaki işi karar listesinin tamamlanmamış satırlarından belirle; ilgili senaryoyu ve mevcut kodu kontrol et.

## Mimari

---

**Altıgen mimari. Bağımlılık yalnızca içe doğru akar: cli → adapter → core.**

- **core:** Domain ve application.

  - Kurallar domain'de, sade Rust nesnelerinde durur. Domain dosya okumaz, Java ayrıştırmaz ve dış crate kullanmaz.

  - Application kullanım senaryolarını yürütür; dış ihtiyaçları port'larla ister.

- **type-model:** Tip şekli ve sınıflandırma (veri yapısı, nesne, melez); core'un tek bağımlılığıdır ve kendisi hiçbir crate'e bağımlı değildir. Başka araçlarla paylaşılmak üzere ortak repoya taşınacak; dil bilmez (`crates/type-model/tests/language_neutral.rs`).

- **Adapter crate'leri:** Port'ları gerçek teknolojiye bağlar ve iş kuralı taşımaz.

  - `class-file`: Derlenmiş Java sınıflarından tip şeklini okur; core'a değil yalnızca `type-model`'e bağlıdır.

  - `java-source`: Java kaynak kodunu ayrıştırır ve tiplerini çözer (`Resolver`); core'a değil yalnızca `type-model`'e bağlıdır.

  - `java-mapping`: Ayrıştırılan Java'yı `java-source`'un çözümüyle domain'in kod modeline çevirir.

  - `rust-source`: Cargo projesini yükler; Rust kaynak ve tip bilgisini aynı anlamsal modelden port'lara aktarır.

- **cli:** Nesneleri birbirine bağlar ve aracı başlatır.

- Her katman ayrı bir crate'tir; bağımlılık yönünü derleyici korur.

- Tip şekli (`TypeShape`), adaptörlerle domain arasındaki sözleşmedir. Değiştirmen gerekirse yalnızca ekleme yap.

- **Domain hiçbir dili bilmez:** Domain'e (`crates/core/src/domain`) dile özgü hiçbir şey girmez; dil adı da yazılmaz.

  - Aşırı yükleme, generic çıkarım, değişken sayıda argüman, lambda ve metot referansı tipleri ile veri akışı bağlarını ilgili dilin adapter'ı çözer. Rust'ta henüz desteklenmeyen yapıyı eksik analiz olarak bildir; boş metot veya uygun çağrı üreterek gizleme.

  - Adapter sonuçları köprü alanlarıyla verir: `Call::returning`, `returning_from`, `keyed_by`, `yielding_keys`; `Lambda` ve `MethodReference` üzerinde `resolving`, `declaring`, `taking`, `fed_by_*`, `expecting`.

  - Dile ait değerler adapter'ın kurduğu `Platform`'dan gelir.

  - Domain'in bir bilgiye ihtiyacı olursa köprü alanı ekle (yalnızca ekleme) ve alanı adapter doldursun.

  - Yeni dil, yeni bir adapter crate'idir: kendi kaynak okuyucusu, tip çözümlemesi ve platformu olur; domain değişmez.

  - Testlerdeki örnek platform (`crates/type-model/src/classification/sample_platform.rs`) yalnızca testler için bir dili modeller; Java'ya benzeyen örnek adlar orada kalabilir. Core testleri onu `sample-platform` özelliğiyle kullanır.

  - `crates/core/tests/domain_language.rs` domain üretim koduna dil ayrıntılarının girmediğini denetler.

## Kapsam

---

**Repo belirli bir projeye ait bilgi taşımaz. Java ve Rust kapsamını kendi doğrulanmış senaryolarıyla değerlendir.**

- Belgelere, testlere, test verilerine ve commit mesajlarına gerçek bir projenin sınıf, paket ya da dosya adlarını ve bulgu sayılarını yazma.

- Örneklerde genel adlar kullan: `Order`, `Customer`, `Wallet`.

## Komutlar

---

**Komutlar repo kökünde çalışır.**

- Test: `cargo test --workspace`

- Biçim: `cargo fmt --all --check`

- Lint: `cargo clippy --workspace --all-targets -- -D warnings`

- Örnek projeler (Maven, JDK ve ısınmış `~/.m2` gerekir): `cargo test -p law-of-demeter-cli --test examples -- --ignored`

- Rust kaynak testleri uyumlu Cargo/rustc, rust-src ve proc macro sunucusu gerektirir; ayrıntılar [Rust CLI belgesindedir](docs/rust-cli.md). Docker testlerini [konteyner belgesindeki](docs/container.md) açık komutlarla çalıştır.

## Test Driven Development

---

**Davranış değişikliği testle başlar.**

1. Davranışı anlatan testi yaz ve kırmızı olduğunu gör. Test, derleme hatası ya da yanlış kurulum yüzünden değil, beklenen davranışın yokluğu yüzünden kırılmalı.

2. Testi geçirecek en az kodu yaz.

3. Testler yeşilken refactor et.

- **Her test:**

  - Kur, işlet, denetle düzenindedir. Bölümler boş satırla ayrılır; bölüm yorumu yazılmaz.

  - Tek bir davranışı sınar ve adı o davranışı söyler.

  - Çağıranın kullandığı arayüzden sınar; özel yardımcıları ve iç yapıyı sınamaz.

  - Beklenen değeri implementasyondan bağımsız yazar.

- **İlk çalıştırmada yeşil olan test:** Kodu geçici olarak bozarak testin hatayı yakaladığını göster, sonra kodu geri al.

- **Dış kütüphane:** Davranışını kullanmadan önce learning test ile sına.

- **Yanlış alarm:** Gerçek bir Java projesinde bulunan her yanlış alarm yeni bir senaryoya ve teste dönüşür; senaryo genel adlarla yazılır, projenin adı geçmez.

## Kod

---

**Niyeti adlar ve yapı anlatsın.**

- Kodda yorum yazma.

- Kod, test adları ve dal adları İngilizce olsun.

- Gerekmeyen öğeyi `pub` yapma.

- Beklenen hatayı `Result` ile bildir. Üretim yolunda `unwrap` ya da `expect` kullanma.

- Yeni bağımlılığı yalnızca adapter ya da cli crate'ine ekle.

## Commit

---

**Mantıksal parça başına küçük commit.**

- Her commit derlenir; testleri, biçim ve lint denetimini geçer.

- Mesaj tek satır ve Türkçe olsun; Conventional Commits biçiminde, kapsam parantez içinde.

- Gövde ve ortak yazar satırı ekleme. Bir mesajda iki işi birleştirme.
