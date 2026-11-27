#!/usr/bin/env bash
# 下载区分说话人用的声纹模型（3D-Speaker CAM++ 中文版，Apache-2.0，约 28MB）到 resources/。
# 已存在且校验通过时跳过。国内网络走 hf-mirror。
set -euo pipefail
cd "$(dirname "$0")/.."

FILE="resources/speaker_campplus_zh.onnx"
SHA256="e6af4d4c444f3dab01d991bb9b7d5af98eb979e329f6c8880a19d5553561ed25"
URL="${TINGYI_HF_ENDPOINT:-https://hf-mirror.com}/csukuangfj/speaker-embedding-models/resolve/main/3dspeaker_speech_campplus_sv_zh-cn_16k-common.onnx"

check() { [[ -f "$FILE" ]] && [[ "$(shasum -a 256 "$FILE" | cut -d' ' -f1)" == "$SHA256" ]]; }

if check; then
  exit 0
fi
echo "下载声纹模型 → $FILE"
curl -fL --retry 3 -o "$FILE.part" "$URL"
mv "$FILE.part" "$FILE"
if ! check; then
  echo "声纹模型校验失败，请删除 $FILE 后重试" >&2
  exit 1
fi
echo "声纹模型已就绪"
