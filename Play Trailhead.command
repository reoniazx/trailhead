#!/bin/zsh
set -e
cd "${0:A:h}"
export PATH="$HOME/.cargo/bin:$PATH"
exec cargo run --locked
