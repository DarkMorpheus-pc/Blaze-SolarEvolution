#!/usr/bin/env python3
"""Blaze Model Foundry - Stage 4: GGUF Quantizer, Multi-LoRA Exporter & Ollama Modelfile Generator.

Exports a trained SFT/GRPO checkpoint to:
1. Standalone quantized GGUF (`q4_k_m`, `q5_k_m`, `q8_0`) ready for Blaze AI Studio `.gguf` import
2. Ready-to-run Ollama `Modelfile` (`ollama create blaze-coder:7b -f Modelfile`)
3. Optional hot-swappable GGUF LoRA adapter (`--export-lora-gguf`) for `llama-server --lora`
   so Blaze AI Studio's `Hibrit (MiMo + DeepSeek)` Multi-LoRA router can switch brains in 0 ms!
"""

import argparse
from pathlib import Path
import shutil
import subprocess


MODELFILE_TEMPLATE = """FROM ./{gguf_filename}
PARAMETER temperature {temperature}
PARAMETER top_p 0.9
PARAMETER num_ctx {num_ctx}
SYSTEM \"\"\"{system_prompt}\"\"\"
"""


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(
        description="Export trained Blaze checkpoint to GGUF + Ollama Modelfile + optional LoRA GGUF."
    )
    parser.add_argument(
        "--checkpoint",
        type=Path,
        default=Path("checkpoints/blaze-grpo-lora"),
        help="Trained LoRA or merged checkpoint directory",
    )
    parser.add_argument("--export-dir", type=Path, default=Path("exports/blaze-7b"))
    parser.add_argument("--model-name", default="blaze-custom:7b", help="Target Ollama model tag")
    parser.add_argument(
        "--quant",
        default="q4_k_m",
        choices=["q4_k_m", "q5_k_m", "q8_0", "f16"],
        help="GGUF quantization method",
    )
    parser.add_argument("--num-ctx", type=int, default=8192)
    parser.add_argument("--temperature", type=float, default=0.35)
    parser.add_argument(
        "--llama-cpp-dir",
        type=Path,
        default=Path("llama.cpp"),
        help="Path to llama.cpp checkout when exporting standalone GGUF LoRA adapters",
    )
    parser.add_argument(
        "--base-hf-dir",
        type=Path,
        default=None,
        help="Unquantized HF base model directory for convert_lora_to_gguf.py",
    )
    parser.add_argument(
        "--export-lora-gguf",
        action="store_true",
        help="Also convert the PEFT LoRA adapter into a hot-swappable GGUF LoRA file for llama-server",
    )
    parser.add_argument(
        "--modelfile-only",
        action="store_true",
        help="Generate Modelfile for an already-exported GGUF inside --export-dir",
    )
    return parser.parse_args()


def write_ollama_modelfile(
    export_dir: Path,
    gguf_filename: str,
    model_name: str,
    temperature: float,
    num_ctx: int,
) -> Path:
    sys_prompt = (
        "Sen BlazeOS SolarEvolution uzerinde calisan uzman kodlama, matematik ve sistem mimarisi "
        "asistanisin. Adim adim <think>...</think> blogunda ozlu dusun, ardindan eksiksiz yanit ver."
    )
    modelfile_path = export_dir / "Modelfile"
    modelfile_path.write_text(
        MODELFILE_TEMPLATE.format(
            gguf_filename=gguf_filename,
            temperature=temperature,
            num_ctx=num_ctx,
            system_prompt=sys_prompt,
        ),
        encoding="utf-8",
    )
    print(f"Generated Ollama Modelfile -> {modelfile_path}")
    print(f"Import via CLI:   ollama create {model_name} -f {modelfile_path}")
    print("Import via GUI:   Blaze AI Motion -> Yerel Modeller -> .gguf Ice Aktar")
    return modelfile_path


def main() -> int:
    args = parse_args()
    args.export_dir.mkdir(parents=True, exist_ok=True)
    safe_stem = args.model_name.replace(":", "-").replace("/", "-")
    expected_gguf = f"{safe_stem}-{args.quant.upper()}.gguf"

    if not args.modelfile_only:
        from unsloth import FastLanguageModel

        model, tokenizer = FastLanguageModel.from_pretrained(
            model_name=str(args.checkpoint),
            max_seq_length=args.num_ctx,
            load_in_4bit=True,
        )
        model.save_pretrained_gguf(
            str(args.export_dir),
            tokenizer,
            quantization_method=args.quant,
        )
        gguf_candidates = sorted(args.export_dir.glob("*.gguf"), key=lambda p: p.stat().st_mtime)
        if gguf_candidates:
            newest = gguf_candidates[-1]
            target = args.export_dir / expected_gguf
            if newest != target:
                shutil.move(str(newest), str(target))

    write_ollama_modelfile(
        args.export_dir,
        expected_gguf,
        args.model_name,
        args.temperature,
        args.num_ctx,
    )

    if args.export_lora_gguf:
        converter = args.llama_cpp_dir / "convert_lora_to_gguf.py"
        if not converter.is_file() or args.base_hf_dir is None:
            raise SystemExit(
                "--export-lora-gguf requires --llama-cpp-dir pointing to llama.cpp and --base-hf-dir."
            )
        lora_out = args.export_dir / f"{safe_stem}-lora.gguf"
        subprocess.run(
            [
                "python3",
                str(converter),
                "--base",
                str(args.base_hf_dir),
                "--outfile",
                str(lora_out),
                str(args.checkpoint),
            ],
            check=True,
        )
        print(f"Exported llama-server hot-swappable LoRA -> {lora_out}")
        print(
            f"Run Multi-LoRA server: llama-server -m base.gguf --lora {lora_out} --port 8080"
        )

    return 0


if __name__ == "__main__":
    raise SystemExit(main())
