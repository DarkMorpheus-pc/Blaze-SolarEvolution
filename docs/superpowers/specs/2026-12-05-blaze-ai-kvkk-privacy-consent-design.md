# Blaze AI Motion & Circle to Search — KVKK / Gizlilik Onay Kapisi ve Veri Yolu Seffafligi Tasarimi

- **Tarih:** 2026-12-05
- **Durum:** Onaylandi
- **Kapsam:** `solar-common` (`config.rs`), `solar-shell` (`ai_privacy.rs`, `blazeai.rs`, `voice_pipeline.rs`, `image_gen.rs`, `omnibar.rs`, `magic_pointer_gui.rs`, `studio_views.rs`, `settings_gui.rs`, `main.rs`)

## 1. Amac ve Neden
Blaze AI Motion ve Circle to Search; yazi istemleri, kirpilmis ekran goruntuleri (`grim` / lasso), mikrofon ses kayitlari, yerel hafiza baglami (`brain/memory.md`, capraz sohbet hatirlama) ve ajan araci ciktilarini (dosya okuma, komut ciktisi, Chrome CDP DOM) isleyebilmektedir. Mevcut kod tabaninda ilk erisimden once calisan bir KVKK/GDPR aydinlatma metni, acik riza kaydi, onay geri cekme mekanizmasi veya canli Bulut/Yerel veri yolu gostergesi bulunmamaktadir.

BlazeOS'un merkezi AI sunucusu ve telemetrisi yoktur (BYOK + yerel Ollama). Ancak bulut saglayici secildiginde veriler dogrudan ucuncu taraf (cogunlukla yurt disi) API'lere aktarilir; ayrica `whisper-cpp` yokken Gemini ses dokumu, anahtarsiz FLUX gorsel uretimi ve otomatik web arastirmasi yerel modda bile dis aga cikabilir. Bu nedenle yerel modeller dahil tum AI ozelliklerinden once acik, versiyonlu ve arka ucta zorunlu denetlenen bir gizlilik/yasal onay katmani zorunludur.

## 2. Hedefler ve Sinirlar
- **Hedefler:**
  - TR ve EN dillerinde ortak, acik ve okunabilir KVKK / Gizlilik & AI Sorumluluk aydinlatma metni ve onay kapisi.
  - Versiyonlu (`CURRENT_AI_PRIVACY_CONSENT_VERSION = 1`), kapsamli (`None` | `LocalOnly` | `CloudAndLocal`) ve RFC 3339 zaman damgali onay kaydi.
  - Arayuz atlatilsa bile gecersiz/eksik onayda tek bir LLM, ses bulut yedegi, gorsel uretimi veya web arastirmasi isteginin cikmamasini saglayan arka uc kilidi.
  - Blaze AI Motion, Klasik Omnibar AI paneli ve Circle to Search uzerinde surekli gorunur, tiklanabilir **Bulut / Yerel** veri yolu rozeti.
  - Onay geri cekme, kapsam degistirme ve kapsamli yerel AI veri temizleme (sohbetler, `memory.json`, `brain/*`, uretilen gorseller, izole `chrome-profile`, istege bagli ayri `blazeai_secrets.json` silme).
- **Hedef Disi:**
  - Klasik Omnibar (`Super+Space`) masaustu uygulama baslaticisini ve hesap makinesini kilitlememek (yalnizca AI ozellikleri kapida tutulur).
  - Yerel veri temizlerken kullanicinin indirdigi GB boyutundaki Ollama/Whisper/Piper model dosyalarini silmemek.
- **Kisitlar:**
  - Kaynak kodlarda ve paketlerde sifir `/home/<kullanici>` yolu, sifir emoji.
  - Tum mevcut ve yeni Rust birim testleri + UEFI OVMF ve Legacy BIOS canli QEMU gorsel dogrulamasi zorunlu.

## 3. Yaklasimlar ve Secilen Mimari
- **Yaklasim A (Elendi — Yalnizca Arayuzde Tek `bool` Bayrak):** Arayuz disindan veya gizli geri donus yollarindan (Gemini ses, anahtarsiz FLUX, DuckDuckGo web arastirmasi) veri sizmasini engellemez; KVKK md. 9 yurt disi bulut aktarimini yerel kullanimdan ayirmaz.
- **Yaklasim B (Secildi — Iki Kapsamli Versiyonlu Onay + Arka Uc Kalkanlari):**
  - `AiPrivacyConsentScope::{None, LocalOnly, CloudAndLocal}` ile hem yerel kullanim oncesi KVKK/sorumluluk aydinlatmasi alinir, hem bulut yurt disi aktarimi ayri acik rizaya baglanir.
  - `LocalOnly` secildiginde saglayici Ollama'ya alinir; bulut LLM, Gemini ses yedegi, bulut FLUX/DALL-E/Imagen ve otomatik web arastirmasi arka ucta sertce engellenir.
  - `CloudAndLocal` secildiginde tum saglayicilar etkinlesir ve canli **Bulut / Yerel** rozeti aktif veri yolunu her an gosterir.

## 4. Bilesen Tasarimi
1. **`solar-common/src/config.rs`:** `CURRENT_AI_PRIVACY_CONSENT_VERSION = 1`, `AiPrivacyConsentScope`, `OmnibarConfig` onay alanlari ve saf yardimci metodlar (`has_valid_ai_consent`, `allows_cloud_ai`, `is_cloud_endpoint`, `grant_ai_privacy_consent`, `revoke_ai_privacy_consent`).
2. **`solar-shell/src/ai_privacy.rs`:**
   - Saf politika ve karar motoru (`check_ai_request_consent`, `route_badge_info`, `effective_gemini_stt_key`, `purge_all_local_ai_data_in_dir`, `ai_privacy_notice_sections`, `format_ai_privacy_status_json`).
   - Ortak GTK4 bilesenleri (`build_ai_consent_gate_panel`, `open_ai_privacy_notice_modal`, `build_route_badge_button`, `update_route_badge`).
3. **Arka Uc Kalkanlari (`blazeai.rs`, `voice_pipeline.rs`, `image_gen.rs`):**
   - Her AI cagrisi oncesi `check_ai_request_consent` kontrolu; `LocalOnly` modunda dis web arastirmasi, `[WEB_OKU]`, Gemini ses yedegi ve bulut gorsel uretimi kesin engelli.
4. **Arayuz Entegrasyonu:**
   - **Blaze AI Motion & Klasik Omnibar (`omnibar.rs`):** Studio modunda tam kart kapisi, Klasik Omnibar'da yalnizca AI paneli kapisi (uygulama baslatici acik), ust cubuk ve klasik baslikta tiklanabilir Bulut/Yerel rozeti, Gear menusu baglantisi ve kapsamli temizlik.
   - **Blaze AI Motion Ayarlari (`studio_views.rs`):** Yeni `Gizlilik & KVKK` (`privacy`) sekmesi ve `Ctrl+K` komut paleti girdisi.
   - **Circle to Search (`magic_pointer_gui.rs`):** Onay yoksa overlay uzerinde ortak onay karti, hap kartinda canli Bulut/Yerel rozeti ve `LocalOnly` modunda bulut model seciminde yukseltme istemi.
   - **SolarUI Ayarlari (`settings_gui.rs`):** Circle to Search sekmesinde Blaze AI Gizlilik/KVKK durum, metin, geri cekme ve yerel veri temizleme karti.
   - **CLI Teshis (`main.rs`):** `solar-shell ai-privacy-status` JSON ciktisi.
