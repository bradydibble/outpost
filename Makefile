# Memory in MiB; override with make OUTPOST_QEMU_MEMORY=8192 qemu-test.
export OUTPOST_QEMU_MEMORY ?= 16384

.PHONY: solitaire-check pinball-check architecture-check editor-check minesweeper-check qemu-check qemu-redeploy qemu-test qemu-verify qemu-gui-test runtime-check

architecture-check:
	./tests/check-architecture.sh

runtime-check:
	./tests/check-runtime.sh

editor-check:
	./tests/check-editor.sh

minesweeper-check:
	./tests/check-minesweeper.sh

pinball-check:
	cargo fmt --manifest-path applications/pinball/Cargo.toml --check
	cargo test --manifest-path applications/pinball/Cargo.toml --locked
	cargo clippy --manifest-path applications/pinball/Cargo.toml --locked --all-targets -- -D warnings

solitaire-check:
	cargo fmt --manifest-path applications/solitaire/Cargo.toml --check
	cargo test --manifest-path applications/solitaire/Cargo.toml --locked
	cargo clippy --manifest-path applications/solitaire/Cargo.toml --locked --all-targets -- -D warnings

qemu-check:
	./tools/qemu/qemu-test.sh check

qemu-test:
	./tools/qemu/qemu-test.sh test

qemu-redeploy:
	./tools/qemu/qemu-test.sh redeploy

qemu-verify:
	./tools/qemu/qemu-test.sh verify

qemu-gui-test:
	./tools/qemu/qemu-test.sh gui-verify

.PHONY: rpm srpm qemu-rpm rpm-check
rpm:
	./tools/rpm/build.sh

srpm:
	./tools/rpm/build.sh --srpm

qemu-rpm:
	./tools/qemu/qemu-test.sh rpm

rpm-check:
	./tests/check-rpm.sh

.PHONY: qemu-rpm-verify
qemu-rpm-verify:
	./tools/qemu/qemu-test.sh rpm-verify

.PHONY: qemu-rpm-test
qemu-rpm-test:
	./tools/qemu/qemu-test.sh rpm-test

.PHONY: help
help:
	@printf '%s\n' \
	  'Outpost build targets (run from the repository root):' \
	  '  make rpm            Build binary + vendored source RPMs on Linux' \
	  '  make srpm           Build only the vendored source RPM on Linux' \
	  '  make qemu-rpm       Build both RPMs in an isolated Rocky Linux VM' \
	  '  make rpm-check      Check package staging and build entry points' \
	  '  make qemu-rpm-test  Build and test installation in a clean VM' \
	  '' \
	  'Package builds use committed sources and write RPMs to the repository root.' \
	  'Prerequisites and offline rebuilds: packaging/README.md' \
	  'Development and testing: docs/DEVELOPING-OUTPOST.md'

.PHONY: qemu-session-test
qemu-session-test:
	./tools/qemu/qemu-test.sh session-verify

.PHONY: test-e2e-harness
test-e2e-harness:
	python3 -m unittest discover -s tools/gui -p 'test_*.py' -v
	python3 tests/test-gui-session.py
	python3 tests/test-qemu-platform.py
	python3 tests/test-gui-workspaces.py
	sh tests/check-qemu-harness.sh
	python3 tools/qemu/gui-session.py --list

.PHONY: test-e2e-headless
test-e2e-headless:
	sudo OUTPOST_TEST_DISPOSABLE=yes sh tools/gui/run-local-session.sh "$(CURDIR)/test-results/gui" $(if $(CASE),--case $(CASE),)
