# BlazeOS Privacy Policy & KVKK Disclosure

**Data Controller / Veri Sorumlusu:** Bulut Ars. E. (DarkMorpheus) — Morpheus Studio Kurucusu  
**Privacy / KVKK Contact:** `kvkk@blazeos.com.tr` (backup: `Bfiremorpheus@protonmail.com`)  
**Full Web Policy:** https://blazeos.com.tr/privacy/  
**Community Hub Notice:** https://blazeos.online/gizlilik

## 1. Zero Operating System Telemetry
BlazeOS / Blaze SolarEvolution does **not** collect, transmit, or sell operating system usage telemetry, hardware serial identifiers, or behavioral analytics by default.

## 2. Blaze AI Motion & Circle to Search
- **Local-Only Mode (Default):** Local Ollama models, Whisper speech recognition, local TTS, and local vision processing run strictly on your device. No prompts, audio, or screenshots leave your computer.
- **Optional Cloud AI & Web Search:** Cloud providers (Google Gemini, OpenAI, Anthropic, OpenRouter, Groq) are contacted **only** after the user explicitly accepts the versioned in-app KVKK/Privacy consent gate (`v1.0`) and supplies their own API key. API keys are stored locally under mode `0600` (`~/.local/share/solarui/blazeai/blazeai_secrets.json`) and are never transmitted to Morpheus Studio.
- **Consent Revocation & Erasure:** You can revoke AI consent, clear local chat history, and purge cached screenshots at any time under **SolarUI Settings -> AI & Privacy**.

## 3. Updates, Weather & Applications
- **BlazeHouse OTA:** Reads signed DNF5/RPM metadata over HTTPS from public Fedora mirrors and the official BlazeOS repository without sending personal identifiers.
- **Caelestia Weather:** Automatic plaintext IP geolocation is disabled by default; weather fetches occur only when the user explicitly configures a city or coordinates.
- **FireHub:** Browsing and installing applications is anonymous. Optional account sign-in uses Firebase Auth and supports permanent self-service account and review deletion.

## 4. Data Subject Rights (Law No. 6698 KVKK Art. 11 / GDPR)
Requests regarding personal data across BlazeOS websites or online services may be sent to `kvkk@blazeos.com.tr` (backup: `Bfiremorpheus@protonmail.com`) and are answered free of charge within 30 days.
