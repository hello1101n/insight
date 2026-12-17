#!/usr/bin/env bash
# WORKAROUND: ubuntu-24.04 runners ship a Microsoft apt source. That source
# returns 403, so `apt-get update` exits 100 and the install never runs.
set -euo pipefail

if [ "$#" -eq 0 ]; then
  echo "usage: install-apt.sh <package>..." >&2
  exit 1
fi

shopt -s nullglob
sources=(/etc/apt/sources.list.d/microsoft*.list /etc/apt/sources.list.d/microsoft*.sources)
if [ "${#sources[@]}" -gt 0 ]; then
  sudo rm -f "${sources[@]}"
fi

sudo apt-get update
sudo apt-get install -y "$@"
