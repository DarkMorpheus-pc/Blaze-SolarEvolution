# Çekirdek ve Sürücü Kapısı (Kernel / Driver Gate) Tasarımı

Bu belge, 7 Aralık 2026'da `7.3.8` çekirdek yükseltmesi sırasında yaşanan NVIDIA sürücü derlemesi kesintisinin ve `vboxdrv` eksikliğinin kalıcı mimari çözümünü tanımlar.

---

## 1. Temel İlke: Sürücü Hazır Olmadan Yeni Çekirdek Varsayılan Olmaz

Bugünkü akışta (`dnf5 offline _execute`) yeni çekirdek kurulduğunda `kernel-install` hemen yeni çekirdeği GRUB'ın varsayılan girdisi yapar; `akmods` modülü ise sistem yeniden başlatıldıktan sonra (`akmods.service` ile açılış anında) derlenir. Bu yaklaşım iki riske yol açar:

1. Kullanıcı açılışta 1–3 dakika beklemek zorunda kalır; Plymouth/ekran kesintisi yaşanırsa sistemi kapatıp derlemeyi yarıda kesebilir.
2. `akmods` derlemesi başarısız olursa (ör. çekirdek ABI uyumsuzluğu) sistem varsayılan olarak sürücüsüz kırık çekirdeği açmaya çalışır.

**Yeni Kural:** Sistem üzerinde bir `akmods` paketi (`akmod-nvidia`, `akmod-VirtualBox` vb.) varsa ve yeni bir çekirdek kurulmuşsa, **yeni çekirdek için kmod paketi güncelleme sırasında (reboot öncesi) veya ön-doğrulama aşamasında derlenmeden GRUB/Limine varsayılan çekirdeği değiştirilmez.**

---

## 2. Çevrimdışı Güncelleme Sırasındaki Kapı ve Pinning Akışı

```mermaid
flowchart TD
    PRE["pre_transaction: Korunan nesil cekirdeklerini /boot/blaze-generations/ altina pinle"] --> DNF["dnf5 offline _execute calisir ve biter"]
    DNF --> CHK{"Yeni cekirdek kuruldu mu?"}
    CHK -- "Hayir" --> ARCH["Yeni TRIAL nesli icin mevcut cekirdegi arsivle ve reboot et"]
    CHK -- "Evet" --> AKQ{"akmods paketleri mevcut mu?"}
    AKQ -- "Hayir" --> ARCH
    AKQ -- "Evet" --> BLD["Plymouth: Surucu hazirlaniyor -> akmods --kernels NEW_KVER"]
    BLD --> CRIT{"Kritik GPU kmod (orn. nvidia) basarili mi?"}
    CRIT -- "Evet" --> DEF["Yeni cekirdegi arsivle + default + TRIAL yap"]
    CRIT -- "Hayir" --> HOLD["Onceki calisan cekirdek grubby --set-default ile korunur"]
    HOLD --> WARN["Yeni cekirdek BAD isaretlenir + kullaniciya acilista rapor gosterilir"]
```

> **Önemli Sıra Kuralı:** `dnf5` işlemi sırasında `installonly_limit=3` eski çekirdeği silmeden **önce** (`pre_transaction`) korunan nesillerin çekirdek ve `initramfs` artifaktları hardlinklenmelidir. Yeni `TRIAL` neslinin artifaktları ise `dnf5` ve `akmods` tamamlandıktan sonra (`post_transaction`) arşivlenir. Ayrıntılar için bkz. [10-kernel-artifact-pinning.md](./10-kernel-artifact-pinning.md).

### İki Tüketici Sınıfı

Referans makinede iki gerçek `akmods` tüketicisi gözlemlenmiştir: `akmod-nvidia-620.73.04` (ekran/oturum kritik) ve `akmod-VirtualBox-7.2.22` (`7.3.8` üzerinde derlenemediği için `vboxdrv.service` failed durumda). Bu nedenle sürücü kapısı paketleri **kritiklik sınıfına** ayırır:

| Sınıf | Kapsam | Derleme Başarısız Olursa Eylem |
| --- | --- | --- |
| **Kritik (Boot-Blocking)** | GPU ve depolama modülleri (NVIDIA donanımı mevcutsa `akmod-nvidia`) | Yeni çekirdek varsayılan YAPILMAZ (`grubby --set-default` ile çalışan önceki çekirdek korunur); yeni nesil `TRIAL` yerine `bad` durumuna geçirilir ve `notes`/`detail` alanına `DRIVER_FAILED` teşhis kaydı düşülür |
| **Opsiyonel (Non-Blocking)** | `akmod-VirtualBox`, üçüncü taraf ikincil modüller | Eski çekirdeğe dönmeye gerek kalmadan açılışa izin verilir; hata `blaze-doctor` / `System Doctor` uyarı listesine kaydedilir (`vboxdrv` örneğindeki gibi) |

---

## 3. Açılış Anı Yedek Koruması ve Kullanıcı Arayüzü

Eğer kullanıcı güncellemeyi `blazeos-offline-update` dışında (örneğin terminalden `sudo dnf5 upgrade` ile) yapmış ve yeniden başlatmışsa:

1. `-37` (`solarui-config -26`) ile eklenen Plymouth koruması ([10-blaze-akmods.conf](../../blazeos_custom_apps/etc/systemd/system/plymouth-quit.service.d/10-blaze-akmods.conf), [10-blaze-plymouth-message.conf](../../blazeos_custom_apps/etc/systemd/system/akmods.service.d/10-blaze-plymouth-message.conf), [blazeos-plymouth-failsafe](../../blazeos_custom_apps/usr/libexec/blazeos-plymouth-failsafe)) **ikinci savunma hattı** olarak yerinde kalır ve açık bilgilendirme mesajını gösterir.
2. Ayrıca Sprint 1 sağlık kontrolü (`30-gpu-akmods-gate`), NVIDIA donanımı varken `akmods.service` failed olmuşsa veya `modinfo -k $(uname -r) nvidia` modülü yoksa sistem neslini `GOOD` ilan etmez; bir sonraki yeniden başlatmada çalışan önceki çekirdeğe/nesle döner.

---

## 4. Secure Boot / MOK Kısıtı

- Mevcut referans makinede Secure Boot devre dışıdır (`journalctl`: `secureboot: Secure boot disabled`).
- Ancak Secure Boot açık olan kurulumlarda, çevrimdışı güncelleme ortamında oluşturulan/imzalanan modüllerin MOK anahtarı (`/etc/pki/akmods/`) daha önce sisteme kaydedilmiş olmalıdır.
- MOK anahtarı eksik/kayıtlı değilse ve Secure Boot aktifse:
  - Kapı bunu **derleme öncesi** (`mokutil --sb-state` ve MOK anahtarı varlığı) tespit eder; modül yüklenemeyeceği için yeni çekirdeği varsayılan yapmaz ve kullanıcıya açıkça *"Secure Boot açık ve MOK kaydı bulunamadı"* uyarısı üretir.

---

## 5. Offline Update İçinde `akmods` Çalıştırma Kısıtı

`akmods` normalde bir sonraki `$(uname -r)` çekirdeği için değil, `--kernels <yeni_surum>` parametresi verilerek çevrimdışı güncelleme (`dnf5-offline-transaction.service`) ortamında hedef çekirdeğe karşı derlenebilir. Offline ortamda `/usr/src/kernels/<NEW_KVER>` ve `akmod-*` paketi artık disktedir ve derleme ağ gerektirmez. Yine de RPM `%posttrans` çakışmasını önlemek için `akmods --kernels "$NEW_KVER"` yalnızca `dnf5 offline _execute` bittikten sonra (RPM kilidi serbestken) ve tek-örnek kilidiyle (`flock`) çalıştırılmalıdır.
