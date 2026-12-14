#!/usr/bin/env python3
"""Blaze Model Foundry - Stage 2: QLoRA Supervised Fine-Tuning (Unsloth + TRL).

Fine-tunes Qwen 3.5 / Qwen 2.5 / DeepSeek-R1-Distill-Qwen (4B, 7B, 8B, or 14B) on a single
rented 24 GB+ GPU (RTX 4090, L40S, A100) using 4-bit NF4 QLoRA, Unsloth gradient checkpointing,
and ChatML / `<think>` conversation formatting.
"""

import argparse
import json
from pathlib import Path


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(description="Run Unsloth 4-bit QLoRA SFT on Qwen / DeepSeek base.")
    parser.add_argument(
        "--base-model",
        default="unsloth/DeepSeek-R1-Distill-Qwen-7B-unsloth-bnb-4bit",
        help="Hugging Face base or Instruct model ID (Qwen 4B/7B/9B or DeepSeek-R1-Distill-Qwen-7B)",
    )
    parser.add_argument("--dataset", type=Path, default=Path("data/train_sft.jsonl"))
    parser.add_argument("--output-dir", type=Path, default=Path("checkpoints/blaze-sft-lora"))
    parser.add_argument("--max-seq-length", type=int, default=4096)
    parser.add_argument("--lora-r", type=int, default=32)
    parser.add_argument("--lora-alpha", type=int, default=64)
    parser.add_argument("--epochs", type=int, default=2)
    parser.add_argument("--batch-size", type=int, default=2)
    parser.add_argument("--grad-accum", type=int, default=8)
    parser.add_argument("--lr", type=float, default=2e-4)
    parser.add_argument(
        "--save-merged-16bit",
        action="store_true",
        help="Also merge LoRA weights into a standalone 16-bit safetensors checkpoint",
    )
    return parser.parse_args()


def main() -> int:
    args = parse_args()
    if not args.dataset.is_file():
        raise SystemExit(
            f"Dataset not found: {args.dataset}. Run 1_distill_dataset.py first."
        )

    import torch
    from datasets import load_dataset
    from trl import SFTConfig, SFTTrainer
    from unsloth import FastLanguageModel

    model, tokenizer = FastLanguageModel.from_pretrained(
        model_name=args.base_model,
        max_seq_length=args.max_seq_length,
        dtype=None,
        load_in_4bit=True,
    )

    model = FastLanguageModel.get_peft_model(
        model,
        r=args.lora_r,
        target_modules=[
            "q_proj",
            "k_proj",
            "v_proj",
            "o_proj",
            "gate_proj",
            "up_proj",
            "down_proj",
        ],
        lora_alpha=args.lora_alpha,
        lora_dropout=0.0,
        bias="none",
        use_gradient_checkpointing="unsloth",
        random_state=3407,
    )

    raw_ds = load_dataset("json", data_files=str(args.dataset), split="train")

    def format_chat_batch(examples: dict) -> dict:
        texts = []
        for msgs in examples["messages"]:
            rendered = tokenizer.apply_chat_template(
                msgs,
                tokenize=False,
                add_generation_prompt=False,
            )
            texts.append(rendered)
        return {"text": texts}

    train_ds = raw_ds.map(format_chat_batch, batched=True, remove_columns=raw_ds.column_names)

    bf16_ok = torch.cuda.is_available() and torch.cuda.is_bf16_supported()
    sft_cfg = SFTConfig(
        output_dir=str(args.output_dir),
        dataset_text_field="text",
        max_seq_length=args.max_seq_length,
        per_device_train_batch_size=args.batch_size,
        gradient_accumulation_steps=args.grad_accum,
        warmup_ratio=0.05,
        num_train_epochs=args.epochs,
        learning_rate=args.lr,
        fp16=not bf16_ok,
        bf16=bf16_ok,
        logging_steps=5,
        optim="adamw_8bit",
        weight_decay=0.01,
        lr_scheduler_type="cosine",
        seed=3407,
        save_strategy="epoch",
        report_to="none",
    )

    trainer = SFTTrainer(
        model=model,
        tokenizer=tokenizer,
        train_dataset=train_ds,
        args=sft_cfg,
    )
    stats = trainer.train()

    args.output_dir.mkdir(parents=True, exist_ok=True)
    model.save_pretrained(str(args.output_dir))
    tokenizer.save_pretrained(str(args.output_dir))

    meta = {
        "base_model": args.base_model,
        "lora_r": args.lora_r,
        "lora_alpha": args.lora_alpha,
        "train_runtime_sec": stats.metrics.get("train_runtime"),
        "train_loss": stats.metrics.get("train_loss"),
    }
    (args.output_dir / "blaze_foundry_meta.json").write_text(
        json.dumps(meta, indent=2), encoding="utf-8"
    )
    print(f"Saved QLoRA adapter -> {args.output_dir}")

    if args.save_merged_16bit:
        merged_dir = args.output_dir.parent / f"{args.output_dir.name}-merged-16bit"
        model.save_pretrained_merged(str(merged_dir), tokenizer, save_method="merged_16bit")
        print(f"Saved merged 16-bit checkpoint -> {merged_dir}")

    return 0


if __name__ == "__main__":
    raise SystemExit(main())
