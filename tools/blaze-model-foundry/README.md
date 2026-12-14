# Blaze Model Foundry — Kiralik GPU ile Qwen / DeepSeek / MiMo Tabanli Model Egitim Seti

Bu dizin, tek bir kiralik GPU sunucusu (RunPod, Vast.ai, Lambda vb. uzerinde **RTX 4090 24 GB**, **L40S 48 GB** veya **A100 80 GB**) kullanarak **Qwen 3.5 / Qwen 2.5** veya **DeepSeek-R1-Distill-Qwen** tabanli kendi uzman modelinizi egitip dogrudan **Blaze AI Motion Stüdyo** icine aktarmaniz icin hazirlanmis 4 asamali araclari icerir.

## 1. Mimari Secim Rehberi (4B - 8B Sinifi)

| Kullanim Senaryosu | Onerilen Taban Model | Lisans | Avantaji |
|---|---|---|---|
| Turkce + Kodlama + Sistem Komutlari | `Qwen/Qwen2.5-7B-Instruct` veya `Qwen3.5-4B/9B` | Apache-2.0 | Bu olcekte en guclu Turkce dil bilgisi ve arac / etiket takibi |
| Adim Adim Mantik (`<think>`) + Hata Denetimi | `deepseek-ai/DeepSeek-R1-Distill-Qwen-7B` | MIT | Hazir DeepSeek-R1 akil yurutme zinciri mirasi |
| Algoritma + RL Kod Uretimi | `XiaomiMiMo/MiMo-7B-RL` | Apache-2.0 | 7B boyutta ust duzey kodlama ve matematik basarisi |

> **Pratik Kural:** Elinde 50.000+ satirlik ham egitim korpusu yoksa `Base` yerine **Instruct / Distill** surumunu taban al. Boylece haftalar suren hizalama yuku yerine 1.000 - 5.000 yuksek kaliteli ornekle birkaç saat icinde uzman model cikarabilirsin.

## 2. Kiralik GPU Sunucu Kurulumu (Ubuntu / Fedora CUDA 12.4+)

```bash
python3 -m venv .venv
source .venv/bin/activate
pip install --upgrade pip
pip install "unsloth[colab-new] @ git+https://github.com/unslothai/unsloth.git"
pip install --no-deps trl peft accelerate bitsandbytes datasets vllm
```

## 3. Uctan Uca 4 Asamali Egitim Akisi

### Asama 1 — Coklu Ogretmen (MiMo + DeepSeek) Veri Damitimi (`1_distill_dataset.py`)

Kodlama sorularini **Xiaomi MiMo-7B-RL**, mantik ve matematik sorularini **DeepSeek-R1** modeline cozdurerek gereksiz uzayan `<think>` bloklarini kirpar, Python AST ve kod blogu tamligini denetler ve temiz `train_sft.jsonl` + `train_grpo_prompts.jsonl` dosyalarini uretir:

```bash
# Hizli cevrimdisi baslangic sablonu olusturmak icin:
python3 1_distill_dataset.py --offline-template-only --out-dir data

# Canli Ollama veya OpenAI-uyumlu ogretmen modellerden veri damitmak icin:
python3 1_distill_dataset.py \
  --seeds my_prompts.jsonl \
  --coder-base-url http://127.0.0.1:11434/v1 \
  --coder-model hf.co/jedisct1/MiMo-7B-RL-GGUF:Q4_K_M \
  --critic-base-url http://127.0.0.1:11434/v1 \
  --critic-model deepseek-r1:7b \
  --max-think-words 260 \
  --out-dir data
```

### Asama 2 — 4-Bit QLoRA Denetimli Ince Ayar / SFT (`2_train_sft_qlora.py`)

Secilen taban modele kendi veri setini, üslubunu ve kodlama disiplinini ogretir (RTX 4090 24 GB uzerinde 2.000 ornek yaklasik 25-40 dakika surer):

```bash
python3 2_train_sft_qlora.py \
  --base-model unsloth/DeepSeek-R1-Distill-Qwen-7B-unsloth-bnb-4bit \
  --dataset data/train_sft.jsonl \
  --output-dir checkpoints/blaze-sft-lora \
  --lora-r 32 \
  --lora-alpha 64 \
  --epochs 2
```

### Asama 3 — Ozlu Dusunme Odakli GRPO Pekistirmeli Ogrenme (`3_train_grpo_efficient.py`)

Kucuk modellerin 2.000 kelimelik sonsuz `<think>` dongulerine girmesini engellerken dogru kod ve matematik cozumlerini odullendirir (`format_think_reward`, `concise_reasoning_reward`, `code_completeness_reward`, `reference_anchor_reward`):

```bash
python3 3_train_grpo_efficient.py \
  --sft-checkpoint checkpoints/blaze-sft-lora \
  --dataset data/train_grpo_prompts.jsonl \
  --output-dir checkpoints/blaze-grpo-lora \
  --steps 250
```

### Asama 4 — GGUF Kuantizasyon, Ollama Modelfile ve Multi-LoRA Ciktisi (`4_export_gguf_and_ollama.py`)

Egitilen modeli `Q4_K_M` GGUF formatina cevirir ve Blaze AI Motion ile tam uyumlu `Modelfile` olusturur:

```bash
python3 4_export_gguf_and_ollama.py \
  --checkpoint checkpoints/blaze-grpo-lora \
  --export-dir exports/blaze-7b \
  --model-name blaze-coder:7b \
  --quant q4_k_m
```

## 4. Blaze AI Motion Stüdyo Entegrasyonu

1. **Tek Tikla `.gguf` Ice Aktarma:** Olusan `exports/blaze-7b/blaze-coder-7b-Q4_K_M.gguf` dosyasini makinenize indirin, **Blaze AI Motion -> Yerel Modeller** sekmesindeki **`.gguf Ice Aktar`** dugmesine tiklayip dosyayi secin. Stüdyo otomatik olarak Ollama `Modelfile` olusturup modeli yerel katalogunuza kaydeder.
2. **Sifir Gecikmeli Multi-LoRA (`llama-server`):** Ayni Qwen 7B tabani uzerinde hem `mimo_coder_lora.gguf` hem `deepseek_critic_lora.gguf` adaptorlerini `--export-lora-gguf` ile cikarip `llama-server -m qwen-base.gguf --lora mimo_coder_lora.gguf --lora deepseek_critic_lora.gguf --port 8080` komutuyla calistirabilirsiniz. **Blaze AI Motion -> Ayarlar -> Alt Ajanlar & Beyinler** sekmesinde ilgili LoRA dosya adlarini girdiginizde `/usemimobrain`, `/usedeepseekbrain` ve `/usehybridbrain` komutlari istek basina (`"lora": [...]`) anlik beyin gecisi yapar.
