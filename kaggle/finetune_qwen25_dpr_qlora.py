"""
NHAI Hackathon 8.0 — Anti-Overfitting Kaggle 2x T4 QLoRA Fine-Tuning Script
- Uses ONLY synthetic highway DPR data (train_synthetic.jsonl / val_synthetic.jsonl)
- Official NH-753B sample DPR is strictly held out as the zero-leakage test set
- Prevents overfitting/underfitting via stratified 350/70 split, lora_dropout=0.05,
  weight_decay=0.01, cosine LR schedule, eval_loss monitoring, and EarlyStoppingCallback.

Run on Kaggle (GPU T4 x2):
  pip install -q unsloth trl datasets bitsandbytes accelerate
  python finetune_qwen25_dpr_qlora.py
"""

import json
import os
from datasets import Dataset
from unsloth import FastLanguageModel
from trl import SFTTrainer
from transformers import EarlyStoppingCallback, TrainingArguments

MODEL_NAME = os.environ.get("BASE_MODEL", "Qwen/Qwen2.5-1.5B-Instruct")
MAX_SEQ_LEN = 1536
OUTPUT_DIR = "./nhai_dpr_qwen_lora"
GGUF_DIR = "./nhai_dpr_qwen_gguf"
TRAIN_PATH = os.environ.get("TRAIN_JSONL", "train_synthetic.jsonl")
VAL_PATH = os.environ.get("VAL_JSONL", "val_synthetic.jsonl")


def load_jsonl(path):
    rows = []
    with open(path, "r", encoding="utf-8") as f:
        for line in f:
            if line.strip():
                rows.append(json.loads(line))
    return rows


def assert_zero_leakage(rows):
    forbidden = ["753b", "netrang", "sagbara", "dediapada", "116+670", "172+900", "150+250", "24760"]
    blob = json.dumps(rows).lower()
    for term in forbidden:
        assert term not in blob, f"Leakage detected: {term}"


def format_chat(example):
    text = (
        "<|im_start|>system\n" + example["instruction"] + "<|im_end|>\n"
        "<|im_start|>user\n" + example["input"] + "<|im_end|>\n"
        "<|im_start|>assistant\n" + example["output"] + "<|im_end|>"
    )
    return {"text": text}


def evaluate_json_and_citation_rate(model, tokenizer, val_rows, limit=30):
    FastLanguageModel.for_inference(model)
    valid_json = 0
    exact_clause = 0
    for row in val_rows[:limit]:
        prompt = (
            "<|im_start|>system\n" + row["instruction"] + "<|im_end|>\n"
            "<|im_start|>user\n" + row["input"] + "<|im_end|>\n"
            "<|im_start|>assistant\n"
        )
        inputs = tokenizer(prompt, return_tensors="pt").to(model.device)
        out = model.generate(**inputs, max_new_tokens=200, do_sample=False)
        gen = tokenizer.decode(out[0][inputs["input_ids"].shape[1]:], skip_special_tokens=True)
        try:
            s, e = gen.find("{"), gen.rfind("}")
            parsed = json.loads(gen[s:e + 1])
            valid_json += 1
            gold = json.loads(row["output"])
            if parsed.get("citations") and parsed["citations"][0].get("clause_id") == gold["citations"][0]["clause_id"]:
                exact_clause += 1
        except Exception:
            pass
    n = min(limit, len(val_rows))
    return {"valid_json_pct": round(100 * valid_json / n, 1), "exact_clause_pct": round(100 * exact_clause / n, 1)}


def main():
    train_rows = load_jsonl(TRAIN_PATH)
    val_rows = load_jsonl(VAL_PATH)
    assert_zero_leakage(train_rows)
    assert_zero_leakage(val_rows)
    print(f"Loaded leak-free splits: train={len(train_rows)}, val={len(val_rows)}")

    model, tokenizer = FastLanguageModel.from_pretrained(
        model_name=MODEL_NAME,
        max_seq_length=MAX_SEQ_LEN,
        dtype=None,
        load_in_4bit=True,
    )

    base_metrics = evaluate_json_and_citation_rate(model, tokenizer, val_rows)
    print("Base model validation metrics:", base_metrics)

    model = FastLanguageModel.get_peft_model(
        model,
        r=16,
        target_modules=["q_proj", "k_proj", "v_proj", "o_proj", "gate_proj", "up_proj", "down_proj"],
        lora_alpha=16,
        lora_dropout=0.05,
        bias="none",
        use_gradient_checkpointing="unsloth",
    )

    train_ds = Dataset.from_list(train_rows).map(format_chat)
    val_ds = Dataset.from_list(val_rows).map(format_chat)

    trainer = SFTTrainer(
        model=model,
        tokenizer=tokenizer,
        train_dataset=train_ds,
        eval_dataset=val_ds,
        dataset_text_field="text",
        max_seq_length=MAX_SEQ_LEN,
        callbacks=[EarlyStoppingCallback(early_stopping_patience=3)],
        args=TrainingArguments(
            per_device_train_batch_size=2,
            per_device_eval_batch_size=2,
            gradient_accumulation_steps=4,
            warmup_ratio=0.1,
            num_train_epochs=3,
            learning_rate=1.5e-4,
            lr_scheduler_type="cosine",
            weight_decay=0.01,
            max_grad_norm=1.0,
            fp16=True,
            eval_strategy="steps",
            eval_steps=20,
            save_strategy="steps",
            save_steps=20,
            load_best_model_at_end=True,
            metric_for_best_model="eval_loss",
            logging_steps=10,
            output_dir=OUTPUT_DIR,
            report_to="none",
        ),
    )
    trainer.train()

    ft_metrics = evaluate_json_and_citation_rate(model, tokenizer, val_rows)
    print("Fine-tuned model validation metrics:", ft_metrics)

    os.makedirs(GGUF_DIR, exist_ok=True)
    model.save_pretrained_gguf(GGUF_DIR, tokenizer, quantization_method="q4_k_m")
    print(f"Exported Q4_K_M GGUF to {GGUF_DIR}")


if __name__ == "__main__":
    main()
