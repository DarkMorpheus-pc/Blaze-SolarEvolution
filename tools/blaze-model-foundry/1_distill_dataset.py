#!/usr/bin/env python3
"""Blaze Model Foundry - Stage 1: Multi-Teacher Distillation & JSONL Dataset Builder.

Builds high-signal SFT (`train_sft.jsonl`) and GRPO (`train_grpo_prompts.jsonl`) datasets
from seed prompts by querying OpenAI-compatible or Ollama teacher endpoints (for example,
Xiaomi MiMo-7B-RL for clean code/algorithms and DeepSeek-R1 for step-by-step reasoning),
enforcing strict `<think>...</think>` conciseness and zero truncated code blocks.
"""

import argparse
import ast
import json
from pathlib import Path
import re
import sys
import urllib.error
import urllib.request

DEFAULT_SYSTEM_PROMPT = (
    "Sen BlazeOS uzerinde calisan yuksek dogruluklu bir yazilim muhendisligi, "
    "matematik ve sistem mimarisi asistanisin. Karmaasik sorularda once kisa ve "
    "odakli <think>...</think> blogunda adim adim dusun, ardindan eksiksiz, "
    "dogrulanabilir ve uretim kalitesinde yanit ver. Emoji kullanma."
)

SEED_EXAMPLES = [
    {
        "category": "coding",
        "prompt": "Rust'ta kilitlenme (deadlock) yaratmayan bounded mpsc isci havuzu nasil yazilir?",
        "reference_hint": "async_channel veya tokio::sync::mpsc::channel, Drop ile kanal kapatma",
    },
    {
        "category": "reasoning",
        "prompt": "Bir Btrfs alt bolumunde (subvolume) atomik geri yukleme yaparken veri kaybini nasil onlersin?",
        "reference_hint": "Salt okunur snapshot, yeni yazilabilir klon, fstab / varsayilan subvolume degisimi",
    },
    {
        "category": "math",
        "prompt": "f(x) = x^3 - 6x^2 + 11x - 6 polinomunun koklerini ve yerel ekstremum noktalarini bul.",
        "reference_hint": "Kokler: 1, 2, 3; f'(x) = 3x^2 - 12x + 11 = 0 -> x = 2 +- 1/sqrt(3)",
    },
]

THINK_RE = re.compile(r"<think>(.*?)</think>", re.DOTALL)
PYTHON_FENCE_RE = re.compile(r"```python\s*\n(.*?)```", re.DOTALL)


def call_teacher_chat(
    base_url: str,
    api_key: str,
    model: str,
    system_prompt: str,
    user_prompt: str,
    max_tokens: int = 2048,
    temperature: float = 0.3,
) -> str:
    url = f"{base_url.rstrip('/')}/chat/completions"
    payload = {
        "model": model,
        "temperature": temperature,
        "max_tokens": max_tokens,
        "messages": [
            {"role": "system", "content": system_prompt},
            {"role": "user", "content": user_prompt},
        ],
    }
    headers = {"Content-Type": "application/json"}
    if api_key:
        headers["Authorization"] = f"Bearer {api_key}"

    req = urllib.request.Request(
        url,
        data=json.dumps(payload).encode("utf-8"),
        headers=headers,
        method="POST",
    )
    try:
        with urllib.request.urlopen(req, timeout=120) as resp:
            body = json.loads(resp.read().decode("utf-8"))
    except urllib.error.URLError as exc:
        raise RuntimeError(f"Teacher API request failed ({url}): {exc}") from exc

    msg = body["choices"][0]["message"]
    reasoning = (msg.get("reasoning_content") or "").strip()
    content = (msg.get("content") or "").strip()
    if reasoning and "<think>" not in content:
        return f"<think>\n{reasoning}\n</think>\n\n{content}"
    return content


def compact_thinking_block(text: str, max_think_words: int) -> str:
    match = THINK_RE.search(text)
    if not match:
        return text.strip()
    think_body = match.group(1).strip()
    words = think_body.split()
    if len(words) > max_think_words:
        trimmed = " ".join(words[:max_think_words]).rstrip(".,;:") + "..."
        text = text[: match.start()] + f"<think>\n{trimmed}\n</think>" + text[match.end() :]
    return text.strip()


def passes_quality_gate(reply: str) -> tuple[bool, str]:
    if len(reply.strip()) < 40:
        return False, "reply_too_short"
    if "<think>" in reply and "</think>" not in reply:
        return False, "unclosed_think_tag"
    if reply.count("```") % 2 != 0:
        return False, "unclosed_code_fence"
    for marker in ("// TODO: implement", "# TODO: implement", "// ... rest of code"):
        if marker.lower() in reply.lower():
            return False, "lazy_placeholder_detected"
    for py_block in PYTHON_FENCE_RE.findall(reply):
        try:
            ast.parse(py_block)
        except SyntaxError as exc:
            return False, f"invalid_python_ast:{exc.lineno}"
    return True, "ok"


def load_seed_records(seed_path: Path | None) -> list[dict]:
    if seed_path is None:
        return list(SEED_EXAMPLES)
    records = []
    with seed_path.open("r", encoding="utf-8") as fh:
        for line in fh:
            line = line.strip()
            if not line:
                continue
            records.append(json.loads(line))
    return records


def main() -> int:
    parser = argparse.ArgumentParser(
        description="Build distilled SFT & GRPO JSONL datasets from MiMo / DeepSeek teachers."
    )
    parser.add_argument("--seeds", type=Path, default=None, help="Input JSONL with {'category','prompt'}")
    parser.add_argument("--out-dir", type=Path, default=Path("data"), help="Output dataset directory")
    parser.add_argument(
        "--coder-base-url",
        default="http://127.0.0.1:11434/v1",
        help="OpenAI-compatible /v1 URL for coding teacher (e.g. MiMo-7B-RL)",
    )
    parser.add_argument(
        "--coder-model",
        default="hf.co/jedisct1/MiMo-7B-RL-GGUF:Q4_K_M",
        help="Model ID for coding prompts",
    )
    parser.add_argument(
        "--critic-base-url",
        default="http://127.0.0.1:11434/v1",
        help="OpenAI-compatible /v1 URL for reasoning/math teacher (e.g. DeepSeek-R1)",
    )
    parser.add_argument(
        "--critic-model",
        default="deepseek-r1:7b",
        help="Model ID for reasoning & math prompts",
    )
    parser.add_argument("--api-key", default="", help="Optional Bearer API key (or set TEACHER_API_KEY)")
    parser.add_argument("--max-think-words", type=int, default=260, help="Cap <think> block word count")
    parser.add_argument(
        "--offline-template-only",
        action="store_true",
        help="Write starter SFT + GRPO JSONL templates without querying live teacher endpoints",
    )
    args = parser.parse_args()

    import os

    api_key = args.api_key or os.environ.get("TEACHER_API_KEY", "")
    seeds = load_seed_records(args.seeds)
    args.out_dir.mkdir(parents=True, exist_ok=True)

    sft_path = args.out_dir / "train_sft.jsonl"
    grpo_path = args.out_dir / "train_grpo_prompts.jsonl"

    kept_sft = 0
    kept_grpo = 0
    with (
        sft_path.open("w", encoding="utf-8") as sft_fh,
        grpo_path.open("w", encoding="utf-8") as grpo_fh,
    ):
        for idx, item in enumerate(seeds, start=1):
            cat = item.get("category", "general")
            prompt = item["prompt"].strip()
            ref_hint = item.get("reference_hint", "")

            grpo_row = {
                "prompt": [
                    {"role": "system", "content": DEFAULT_SYSTEM_PROMPT},
                    {"role": "user", "content": prompt},
                ],
                "category": cat,
                "reference_hint": ref_hint,
            }
            grpo_fh.write(json.dumps(grpo_row, ensure_ascii=False) + "\n")
            kept_grpo += 1

            if args.offline_template_only:
                demo_reply = (
                    f"<think>\nProblem kategorisi: {cat}. Anahtar noktalar: {ref_hint or 'dogrudan teknik cozum'}.\n</think>\n\n"
                    f"{item.get('response', ref_hint or 'Ornek egitim yaniti buradaki messages dizisine yazilir.')}"
                )
                ok, reason = True, "template"
            else:
                if cat == "coding":
                    b_url, m_id = args.coder_base_url, args.coder_model
                else:
                    b_url, m_id = args.critic_base_url, args.critic_model
                raw_reply = call_teacher_chat(b_url, api_key, m_id, DEFAULT_SYSTEM_PROMPT, prompt)
                demo_reply = compact_thinking_block(raw_reply, args.max_think_words)
                ok, reason = passes_quality_gate(demo_reply)

            if not ok:
                print(f"[{idx}/{len(seeds)}] SKIP ({reason}): {prompt[:64]}", file=sys.stderr)
                continue

            sft_row = {
                "category": cat,
                "messages": [
                    {"role": "system", "content": DEFAULT_SYSTEM_PROMPT},
                    {"role": "user", "content": prompt},
                    {"role": "assistant", "content": demo_reply},
                ],
            }
            sft_fh.write(json.dumps(sft_row, ensure_ascii=False) + "\n")
            kept_sft += 1

    print(f"Saved {kept_sft} SFT rows -> {sft_path}")
    print(f"Saved {kept_grpo} GRPO prompt rows -> {grpo_path}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
