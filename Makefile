# Builds, installs and checks Burrow. Every package format calls
# `make install`, so the list of installed files lives in one place.

APP_ID := tech.benpaulsen.Burrow

# Where the app will live once installed.
PREFIX ?= /usr/local
# An extra root to copy into now; packagers stage files here.
DESTDIR ?=
ARCH ?= $(shell uname -m)
CARGO ?= cargo
CARGO_FLAGS ?=
# Cargo honours CARGO_TARGET_DIR by itself; the Makefile only needs to know
# where the binary ends up.
TARGET_DIR := $(or $(CARGO_TARGET_DIR),target)

CONTAINER ?= podman
IMAGE ?= burrow-build
# Runs a command in the build environment with the repository at /src.
# Cargo's caches go under build/ so they survive between runs.
CONTAINER_RUN = $(CONTAINER) run --rm -v $(CURDIR):/src -w /src \
	-e CARGO_HOME=/src/build/cargo-home \
	-e CARGO_TARGET_DIR=/src/build/container-target \
	$(IMAGE)

bindir := $(DESTDIR)$(PREFIX)/bin
datadir := $(DESTDIR)$(PREFIX)/share
icondir := $(datadir)/icons/hicolor
# The translations to install: po/LINGUAS, without comments and blank lines.
LINGUAS := $(shell sed -e '/^[[:space:]]*\#/d' -e '/^[[:space:]]*$$/d' po/LINGUAS)

.PHONY: build install uninstall check clean flatpak flatpak-install image image-rebuild container-check ci-fidelity container-fidelity

# i18n.rs bakes the locale directory in from BURROW_LOCALEDIR (build.rs
# reruns when it changes), so a new PREFIX rebuilds.
build:
	BURROW_LOCALEDIR=$(PREFIX)/share/locale $(CARGO) build --release --locked -p burrow $(CARGO_FLAGS)

install: build
	install -Dm755 $(TARGET_DIR)/release/burrow $(bindir)/burrow
	install -Dm644 data/$(APP_ID).desktop $(datadir)/applications/$(APP_ID).desktop
	install -Dm644 data/$(APP_ID).metainfo.xml $(datadir)/metainfo/$(APP_ID).metainfo.xml
	install -Dm644 data/$(APP_ID).gschema.xml $(datadir)/glib-2.0/schemas/$(APP_ID).gschema.xml
	install -Dm644 data/icons/hicolor/scalable/apps/$(APP_ID).svg $(icondir)/scalable/apps/$(APP_ID).svg
	install -Dm644 data/icons/hicolor/symbolic/apps/$(APP_ID)-symbolic.svg $(icondir)/symbolic/apps/$(APP_ID)-symbolic.svg
	for f in data/icons/hicolor/scalable/actions/*.svg; do \
		install -Dm644 $$f $(icondir)/scalable/actions/$$(basename $$f); \
	done
	for lang in $(LINGUAS); do \
		mkdir -p $(datadir)/locale/$$lang/LC_MESSAGES; \
		msgfmt -o $(datadir)/locale/$$lang/LC_MESSAGES/burrow.mo po/$$lang.po; \
	done
ifeq ($(DESTDIR),)
	glib-compile-schemas $(datadir)/glib-2.0/schemas
	gtk-update-icon-cache -qtf $(icondir) || true
endif

uninstall:
	rm -f $(bindir)/burrow
	rm -f $(datadir)/applications/$(APP_ID).desktop
	rm -f $(datadir)/metainfo/$(APP_ID).metainfo.xml
	rm -f $(datadir)/glib-2.0/schemas/$(APP_ID).gschema.xml
	rm -f $(icondir)/scalable/apps/$(APP_ID).svg
	rm -f $(icondir)/symbolic/apps/$(APP_ID)-symbolic.svg
	for f in data/icons/hicolor/scalable/actions/*.svg; do \
		rm -f $(icondir)/scalable/actions/$$(basename $$f); \
	done
	for lang in $(LINGUAS); do \
		rm -f $(datadir)/locale/$$lang/LC_MESSAGES/burrow.mo; \
	done

check:
	$(CARGO) fmt --all --check
	$(CARGO) clippy --workspace --all-targets --locked -- -D warnings
	$(CARGO) test --workspace --locked
	desktop-file-validate data/$(APP_ID).desktop
	appstreamcli validate --no-net data/$(APP_ID).metainfo.xml
	packaging/check-version.sh
	packaging/test-install.sh

FLATPAK_DIR := build/flatpak
FLATPAK_BUNDLE := dist/burrow-$(ARCH).flatpak
# Extra flatpak-builder options, such as --disable-rofiles-fuse where
# FUSE mounts are not allowed.
FLATPAK_BUILDER_FLAGS ?=

# The Flatpak build has no network, so the crates are copied into vendor/
# first and travel into the sandbox with the rest of the source.
flatpak:
	$(CARGO) vendor --locked vendor > /dev/null
	mkdir -p dist
	flatpak-builder --force-clean --arch=$(ARCH) $(FLATPAK_BUILDER_FLAGS) \
		--state-dir=$(FLATPAK_DIR)/state --repo=$(FLATPAK_DIR)/repo \
		$(FLATPAK_DIR)/app packaging/flatpak/$(APP_ID).yml
	flatpak build-bundle --arch=$(ARCH) \
		--runtime-repo=https://dl.flathub.org/repo/flathub.flatpakrepo \
		$(FLATPAK_DIR)/repo $(FLATPAK_BUNDLE) $(APP_ID) stable

flatpak-install: flatpak
	flatpak install --user --reinstall --noninteractive $(FLATPAK_BUNDLE)

# Builds the image only if it is missing; CI builds and caches it first.
image:
	$(CONTAINER) image inspect $(IMAGE) > /dev/null 2>&1 || $(MAKE) image-rebuild

image-rebuild:
	$(CONTAINER) build -t $(IMAGE) -f packaging/Containerfile packaging

# Burrow's GTK tests need a display.
container-check: image
	$(CONTAINER_RUN) xvfb-run -a dbus-run-session -- make check

# The fidelity checks (§17) on a virtual display, as tools/xvfb/run.sh runs
# them. Run it where Xvfb and dbus exist: `make container-fidelity`.
FIDELITY_DIR := build/fixtures
FIDELITY_FILES := $(FIDELITY_DIR)/r1.md $(FIDELITY_DIR)/spacing.md docs/spike/home-server.md \
	$(FIDELITY_DIR)/eof-quote.md $(FIDELITY_DIR)/eof-callout.md $(FIDELITY_DIR)/long-5000.md

ci-fidelity:
	$(CARGO) run -q --locked -p burrow-core --example fixtures -- $(FIDELITY_DIR)
	$(CARGO) build --release --locked -p burrow
	mkdir -p $(HOME)/.config/gtk-4.0
	printf '[Settings]\ngtk-decoration-layout=:close\n' > $(HOME)/.config/gtk-4.0/settings.ini
	fail=0; for f in $(FIDELITY_FILES); do \
		n=$$(basename $$f .md); echo "== $$n"; \
		xvfb-run -a -s '-screen 0 1100x1100x24' env GDK_BACKEND=x11 NO_AT_BRIDGE=1 GSK_RENDERER=cairo \
			TZ=$${TZ:-UTC} timeout 300 dbus-run-session -- \
			$(TARGET_DIR)/release/burrow --fidelity $$f > build/fidelity-$$n.log 2>&1 || fail=1; \
		echo "$$n: $$(grep -c '^PASS' build/fidelity-$$n.log) pass, $$(grep -c '^FAIL' build/fidelity-$$n.log) fail, $$(grep -c '^SKIP' build/fidelity-$$n.log) skip"; \
		if grep -q '^FAIL' build/fidelity-$$n.log; then grep '^FAIL' build/fidelity-$$n.log; fail=1; fi; \
	done; exit $$fail

container-fidelity: image
	$(CONTAINER_RUN) make ci-fidelity

clean:
	rm -rf build dist vendor
