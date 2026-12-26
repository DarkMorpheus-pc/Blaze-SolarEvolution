# BlazeOS Security Policy

## Reporting a Vulnerability
If you discover a security vulnerability in BlazeOS / Blaze SolarEvolution, SolarUI, Akrep, BERE/BERP recovery, the DNF5/RPM OTA repository, or our web properties (`blazeos.com.tr`, `blazeos.online`), please report it privately before public disclosure:

- **Primary Security Contact:** `security@blazeos.com.tr`
- **Backup Contact:** `Bfiremorpheus@protonmail.com`
- **Maintainer:** Bulut Ars. E. (DarkMorpheus) — Morpheus Studio Kurucusu

Please include affected version/package, reproduction steps, and impact assessment. We aim to acknowledge reports within 48 hours and publish signed RPM updates once verified.

## Release Signing & Verification
Official Blaze SolarEvolution 5.12.10 RPM packages, repository metadata (`repomd.xml.asc`), and ISO signatures (`.iso.sig`) are signed with our EdDSA (Ed25519) release key:

- **Key Fingerprint:** `B4F0 0B95 EEFF 80C8 3731 3708 51A9 C9F8 30E0 24EE`
- **Public Key Path (installed system):** `/etc/pki/rpm-gpg/RPM-GPG-KEY-blaze`

Always verify ISO checksums (`sha256sum -c`) and detached GPG signatures (`gpg --verify`) before installation.
