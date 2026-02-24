# Overview

## 1. Create the CA (once)

./gen_ca.sh --out ./daemon/certs

## 2. Sign the daemon server cert

./sign_cert.sh --ca-dir ./daemon/certs --daemon

## 3. Sign a client cert per game server (optionally deploy)

./sign_cert.sh --ca-dir ./daemon/certs --server build --deploy ../servers/build
