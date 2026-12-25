#!/usr/bin/env bash
set -euo pipefail

SKIP_UPLOAD=0
OUTPUT_ZIP="tooly.zip"
UPLOAD_URL="https://storage.to/upload"

while [[ $# -gt 0 ]]; do
  case "$1" in
    --skip-upload)
      SKIP_UPLOAD=1
      shift
      ;;
    --output)
      OUTPUT_ZIP="$2"
      shift 2
      ;;
    --upload-url)
      UPLOAD_URL="$2"
      shift 2
      ;;
    *)
      echo "Unknown option: $1" >&2
      exit 1
      ;;
  esac
done

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PS_SCRIPT="$SCRIPT_DIR/package-and-upload.ps1"

ARGS=("-NoProfile" "-ExecutionPolicy" "Bypass" "-File" "$PS_SCRIPT" "-OutputZip" "$OUTPUT_ZIP" "-UploadUrl" "$UPLOAD_URL")
if [[ "$SKIP_UPLOAD" -eq 1 ]]; then
  ARGS+=("-SkipUpload")
fi

powershell.exe "${ARGS[@]}"
