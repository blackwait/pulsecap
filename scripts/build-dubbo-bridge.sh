#!/bin/sh
set -eu

MAVEN_BIN="${MAVEN_BIN:-}"
if [ -z "$MAVEN_BIN" ]; then
  if command -v mvn >/dev/null 2>&1; then
    MAVEN_BIN="$(command -v mvn)"
  elif [ -x "/Users/black/Downloads/apache-maven-3.9.9/bin/mvn" ]; then
    MAVEN_BIN="/Users/black/Downloads/apache-maven-3.9.9/bin/mvn"
  else
    echo "Maven not found. Set MAVEN_BIN to build the optional Dubbo Bridge." >&2
    exit 1
  fi
fi

"$MAVEN_BIN" -f dubbo-bridge/pom.xml -DskipTests package
