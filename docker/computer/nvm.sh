#!/bin/bash
# nvm is a function of the shell, and every command of a nano gets a new one. So this makes a program of it:
# `nvm install 22`, then `nvm exec 22 npm test`. What it installs stays in the nano's home folder.
#
# It refuses to work with a prefix for npm, which is only for the Node.js that came with the image.
unset NPM_CONFIG_PREFIX
export NVM_DIR="$HOME/.nvm"
mkdir -p "$NVM_DIR"
ln -sf /usr/local/lib/nvm/nvm.sh /usr/local/lib/nvm/nvm-exec "$NVM_DIR/"
. "$NVM_DIR/nvm.sh" --no-use
nvm "$@"
