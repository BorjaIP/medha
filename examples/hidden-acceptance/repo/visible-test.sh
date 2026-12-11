#!/usr/bin/env bash
# The worker's own test. It sees this one and not the hidden suite.
[ "$(bash "$(dirname "$0")/slug.sh" "Hello World")" = "hello-world" ] || { echo "FAIL Hello World"; exit 1; }
echo "ok"
