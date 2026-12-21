# Synoptique (fili-doctor): build, test and install.
#
#   make                build the release binary
#   make test           unit tests, translations, bar menu, ctl catalog
#   make check          formatting, then make test
#   make dev run        quick build without link-time optimisation, then the window with the QML read from the sources
#   sudo make install   install under /usr/local (PREFIX=/usr for a system package)
#   make install-data   everything but the programs (launcher, icon, licences, what the shell reads)
PREFIX ?= /usr/local
DESTDIR ?=
BINDIR ?= $(PREFIX)/bin
DATADIR ?= $(PREFIX)/share
CARGO ?= cargo
TARGET_DIR ?= $(if $(CARGO_TARGET_DIR),$(CARGO_TARGET_DIR),target)
# cxx-qt finds Qt through qmake (Qt 6 only)
QMAKE ?= $(firstword $(wildcard /usr/lib/qt6/bin/qmake6 /usr/lib64/qt6/bin/qmake6 /usr/lib/qt6/bin/qmake /usr/lib64/qt6/bin/qmake) $(shell command -v qmake6 qmake-qt6 2>/dev/null))
export QMAKE

.PHONY: all build dev run test check install install-data uninstall

all: build

build:
	$(CARGO) build --workspace --release --locked

test: build
	$(CARGO) test --workspace --release --locked
	python3 -I scripts/check-i18n.py
	python3 -I scripts/check-shell-menu.py
	python3 -I scripts/fili-api-lint --app .

check:
	$(CARGO) clippy --release --locked --all-targets -- -D warnings
	$(CARGO) fmt --all --check
	$(MAKE) test

install: build install-data
	install -Dm755 $(TARGET_DIR)/release/fili-doctor $(DESTDIR)$(BINDIR)/fili-doctor
	ln -sf fili-doctor $(DESTDIR)$(BINDIR)/synoptique
	install -Dm755 $(TARGET_DIR)/release/fili-doctor-window $(DESTDIR)$(BINDIR)/fili-doctor-window

install-data:
	install -Dm644 data/fili-doctor.desktop $(DESTDIR)$(DATADIR)/applications/fili-doctor.desktop
	install -Dm644 icons/fili-doctor.svg $(DESTDIR)$(DATADIR)/icons/hicolor/scalable/apps/fili-doctor.svg
	install -Dm644 LICENSE $(DESTDIR)$(DATADIR)/licenses/fili-doctor/LICENSE
	for f in licenses/*; do install -Dm644 $$f $(DESTDIR)$(DATADIR)/licenses/fili-doctor/$$(basename $$f); done
	mkdir -p $(DESTDIR)$(DATADIR)/filigrane/shell
	cp -r shell/. $(DESTDIR)$(DATADIR)/filigrane/shell/

uninstall:
	rm -f $(DESTDIR)$(BINDIR)/fili-doctor $(DESTDIR)$(BINDIR)/fili-doctor-window $(DESTDIR)$(BINDIR)/synoptique
	rm -f $(DESTDIR)$(DATADIR)/applications/fili-doctor.desktop $(DESTDIR)$(DATADIR)/icons/hicolor/scalable/apps/fili-doctor.svg
	rm -f $(DESTDIR)$(DATADIR)/filigrane/shell/ctl/fili-doctor.json $(DESTDIR)$(DATADIR)/filigrane/shell/appmenu/fili-doctor.json $(DESTDIR)$(DATADIR)/filigrane/shell/lia/fili-doctor.md $(DESTDIR)$(DATADIR)/filigrane/shell/incident/fili-doctor.toml $(DESTDIR)$(DATADIR)/filigrane/shell/incident/fili-doctor-wifi.toml $(DESTDIR)$(DATADIR)/filigrane/shell/incident/fili-doctor-bluetooth.toml $(DESTDIR)$(DATADIR)/filigrane/shell/firewall/fili-doctor.toml $(DESTDIR)$(DATADIR)/filigrane/shell/firewall/fili-doctor-window.toml
	for f in LICENSE licenses/*; do rm -f $(DESTDIR)$(DATADIR)/licenses/fili-doctor/$$(basename $$f); done
	-rmdir $(DESTDIR)$(DATADIR)/licenses/fili-doctor

# Development: after a change of a .qml file just run again, no build (the kit stays the one pinned in Cargo.toml)
dev:
	$(CARGO) build --workspace --profile fast

run:
	@test -x $(TARGET_DIR)/fast/fili-doctor-window || { echo "build first (make dev)" >&2; exit 1; }
	FILI_QML_DIR=$(CURDIR)/qml QT_QUICK_BACKEND=software $(TARGET_DIR)/fast/fili-doctor-window $(ARGS)
