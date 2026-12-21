SHELL := /bin/bash
.DEFAULT_GOAL := help
export VM ?= pug-dev

# Source nvm explicitly because Make uses a non-interactive shell.
NODE = . "$${NVM_DIR:-$$HOME/.nvm}/nvm.sh" && nvm use --silent 24
VM_TASK = python3 -B scripts/dev.py

.PHONY: help dev dev-web dev-server test test-web test-linux build-web build deploy

help:
	@printf '%s\n' \
	  'make dev         Vite + Ubuntu backend with live reload' \
	  'make dev-web     Vite on 127.0.0.1:19527' \
	  'make dev-server  Ubuntu backend forwarded to 127.0.0.1:19528' \
	  'make test        Local Rust, workflow and web tests' \
	  'make test-linux  Rust tests on the Ubuntu VM' \
	  'make build-web   Build web/dist locally' \
	  'make build       Build a Linux executable on the Ubuntu VM' \
	  'make deploy      Build and install on the Ubuntu VM' \
	  'Override the SSH target with VM=user@host (default: pug-dev).'

web/node_modules/.package-lock.json: web/package.json web/package-lock.json
	@$(NODE) && npm --prefix web ci

dev: web/node_modules/.package-lock.json
	@$(NODE) && $(VM_TASK) dev

dev-web: web/node_modules/.package-lock.json
	@$(NODE) && npm --prefix web run dev

dev-server test-linux:
	@$(VM_TASK) $@

test: test-web
	python3 -B scripts/dev_test.py
	cargo test --locked

test-web: web/node_modules/.package-lock.json
	@$(NODE) && npm --prefix web test

build-web: web/node_modules/.package-lock.json
	@$(NODE) && npm --prefix web run build

build deploy: build-web
	@$(VM_TASK) $@
