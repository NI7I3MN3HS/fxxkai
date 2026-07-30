#!/bin/sh

set -eu

umask 022
mkdir -p target/distrib
cp scripts/install.sh target/distrib/fxxkai-bootstrap.sh
chmod 0755 target/distrib/fxxkai-bootstrap.sh
