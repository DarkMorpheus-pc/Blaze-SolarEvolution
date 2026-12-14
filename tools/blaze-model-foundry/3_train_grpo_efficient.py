#!/usr/bin/env python3
"""Blaze Model Foundry - Stage 3: Concise-Thinking GRPO Alignment Trainer.

Applies Group Relative Policy Optimization (`GRPOTrainer`) to sharpen coding & math accuracy
while explicitly penalizing bloated, repetitive `<think>` token loops so 4B-8B models run fast
and stay focused on local consumer GPUs and CPUs.
"""

import argparse
import ast
from pathlib import Path
import re

THINK_BLOCK_RE = re.compile(r"^<think>\s*(.*?)\s*</think>\s*(.+)$", re.DOTALL)
PY_FENCE_RE = re.compile(r"```python\s*\n(.*?)```", re.DOTALL)


def extract_completion_text(completion) -> str:
    if isinstance(completion, str):
        return completion
    if isinstance(completion, list) and completion:
        first = completion[0]
        if isinstance(first, dict):
            return str(first.get("content", ""))
    return str(completion)


def format_think_reward(completions, **kwargs) -> list[float]:
    """Rewards clean `<think>...</think>` followed by a substantive final answer."""
    scores = []
    for comp in completions:
        txt = extract_completion_text(comp).strip()
        match = THINK_BLOCK_RE.match(txt)
        if match and len(match.group(2).strip()) >= 32:
            scores.append(1.0)
        elif "<think>" in txt and "</think>" not in txt:
            scores.append(-1.0)
        else:
            scores.append(0.1)
    return scores


def concise_reasoning_reward(completions, **kwargs) -> list[float]:
    """Rewards 60..320 word reasoning chains and penalizes runaway 800+ word loops."""
    scores = []
    for comp in completions:
        txt = extract_completion_text(comp).strip()
        match = THINK_BLOCK_RE.match(txt)
        if not match:
            scores.append(0.0)
            continue
        n_words = len(match.group(1).split())
        if 50 <= n_words <= 320:
            scores.append(1.0)
        elif n_words < 50:
            scores.append(0.4)
        elif n_words <= 600:
            scores.append(0.2)
        else:
            scores.append(-0.8)
    return scores


def code_completeness_reward(completions, **kwargs) -> list[float]:
    """Rewards balanced fences, valid Python ASTs, and zero lazy TODO placeholders."""
    scores = []
    for comp in completions:
        txt = extract_completion_text(comp)
        if txt.count("```") % 2 != 0:
            scores.append(-0.8)
            continue
        lower = txt.lower()
        if "// todo" in lower or "# todo" in lower or "rest of code here" in lower:
            scores.append(-0.6)
            continue
        py_blocks = PY_FENCE_RE.findall(txt)
        if py_blocks:
            all_valid = True
            for block in py_blocks:
                try:
                    ast.parse(block)
                except SyntaxError:
                    all_valid = False
                    break
            scores.append(1.0 if all_valid else -0.5)
        else:
            scores.append(0.3)
    return scores


def reference_anchor_reward(completions, reference_hint=None, **kwargs) -> list[float]:
    """Rewards covering domain concepts listed in `reference_hint` when present."""
    hints = reference_hint or [""] * len(completions)
    scores = []
    for comp, hint in zip(completions, hints):
        txt = extract_completion_text(comp).lower()
        if not hint:
            scores.append(0.2)
            continue
        tokens = [t.strip().lower() for t in re.split(r"[,;/]+", str(hint)) if len(t.strip()) >= 3]
        if not tokens:
            scores.append(0.2)
            continue
        matched = sum(1 for tok in tokens if tok in txt)
        scores.append(round(matched / len(tokens), 4))
    return scores


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(description="Run concise-thinking GRPO alignment.")
    parser.add_argument(
        "--sft-checkpoint",
        default="checkpoints/blaze-sft-lora",
        help="Path to Stage 2 SFT adapter or Hugging Face model ID",
    )
    parser.add_argument("--dataset", type=Path, default=Path("data/train_grpo_prompts.jsonl"))
    parser.add_argument("--output-dir", type=Path, default=Path("checkpoints/blaze-grpo-lora"))
    parser.add_argument("--max-seq-length", type=int, default=4096)
    parser.add_argument("--max-completion-length", type=int, default=1280)
    parser.add_argument("--num-generations", type=int, default=4)
    parser.add_argument("--steps", type=int, default=250)
    parser.add_argument("--lr", type=float, default=5e-6)
    return parser.parse_args()


def main() -> int:
    args = parse_args()
    if not args.dataset.is_file():
        raise SystemExit(
            f"GRPO prompt dataset not found: {args.dataset}. Run 1_distill_dataset.py first."
        )

    import torch
    from datasets import load_dataset
    from trl import GRPOConfig, GRPOTrainer
    from unsloth import FastLanguageModel

    model, tokenizer = FastLanguageModel.from_pretrained(
        model_name=str(args.sft_checkpoint),
        max_seq_length=args.max_seq_length,
        load_in_4bit=True,
        fast_inference=True,
    )

    train_ds = load_dataset("json", data_files=str(args.dataset), split="train")
    bf16_ok = torch.cuda.is_available() and torch.cuda.is_bf16_supported()

    grpo_cfg = GRPOConfig(
        output_dir=str(args.output_dir),
        learning_rate=args.lr,
        per_device_train_batch_size=1,
        gradient_accumulation_steps=4,
        num_generations=args.num_generations,
        max_prompt_length=1024,
        max_completion_length=args.max_completion_length,
        max_steps=args.steps,
        bf16=bf16_ok,
        fp16=not bf16_ok,
        logging_steps=5,
        save_steps=100,
        report_to="none",
    )

    trainer = GRPOTrainer(
        model=model,
        processing_class=tokenizer,
        reward_funcs=[
            format_think_reward,
            concise_reasoning_reward,
            code_completeness_reward,
            reference_anchor_reward,
        ],
        args=grpo_cfg,
        train_dataset=train_ds,
    )
    trainer.train()

    args.output_dir.mkdir(parents=True, exist_ok=True)
    model.save_pretrained(str(args.output_dir))
    tokenizer.save_pretrained(str(args.output_dir))
    print(f"Saved GRPO-aligned checkpoint -> {args.output_dir}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
