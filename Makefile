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
# The tests run as the invoking user, not root, so permission tests are real.
# podman's --userns=keep-id gives the container a passwd entry for the user.
# docker's --user does not, and dbus-daemon refuses to run without one, so
# there the container starts as root and AS_USER drops to the user inside it.
CONTAINER_USER ?= $(if $(filter podman,$(CONTAINER)),--userns=keep-id)
AS_USER ?= $(if $(filter podman,$(CONTAINER)),,packaging/as-user.sh $(shell id -u) $(shell id -g))
# Extra options for the container, such as --cpus=2 to match a CI runner.
CONTAINER_FLAGS ?=
CONTAINER_RUN = $(CONTAINER) run --rm $(CONTAINER_USER) $(CONTAINER_FLAGS) -v $(CURDIR):/src -w /src \
	-e HOME=/src/build/home \
	-e CARGO_HOME=/src/build/cargo-home \
	-e CARGO_TARGET_DIR=/src/build/container-target \
	-e CARGO_INCREMENTAL \
	$(IMAGE)

bindir := $(DESTDIR)$(PREFIX)/bin
datadir := $(DESTDIR)$(PREFIX)/share
icondir := $(datadir)/icons/hicolor
# The translations to install: po/LINGUAS, without comments and blank lines.
LINGUAS := $(shell sed -e '/^[[:space:]]*\#/d' -e '/^[[:space:]]*$$/d' po/LINGUAS)

.PHONY: build install uninstall check clean flatpak flatpak-vendor flatpak-bundle flatpak-install image image-rebuild container-check ci-ui container-ui ci-fidelity container-fidelity ci-layout container-layout ci-a11y container-a11y ci-prune container-prune

# i18n.rs bakes the locale directory in from BURROW_LOCALEDIR (build.rs
# reruns when it changes), so a new PREFIX rebuilds.
build:
	BURROW_LOCALEDIR=$(PREFIX)/share/locale $(CARGO) build --release --locked -p burrow --no-default-features $(CARGO_FLAGS)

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
	$(CARGO) clippy -p burrow --no-default-features --locked -- -D warnings
	$(CARGO) clippy -p burrow-core --no-default-features --all-targets --locked -- -D warnings
	$(CARGO) test --workspace --locked
	desktop-file-validate data/$(APP_ID).desktop
	appstreamcli validate --no-net data/$(APP_ID).metainfo.xml
	packaging/check-version.sh
	tools/i18n/check-pot.sh
	packaging/test-install.sh

FLATPAK_DIR := build/flatpak
FLATPAK_BUNDLE := dist/burrow-$(ARCH).flatpak
# Extra flatpak-builder options, such as --disable-rofiles-fuse where
# FUSE mounts are not allowed.
FLATPAK_BUILDER_FLAGS ?=

# The Flatpak build has no network, so the crates are copied into vendor/
# first and travel into the sandbox with the rest of the source. The release
# workflow runs the two halves apart: its Flatpak image has no cargo.
flatpak: flatpak-vendor
	$(MAKE) flatpak-bundle

flatpak-vendor:
	$(CARGO) vendor --locked vendor > /dev/null

flatpak-bundle:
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
# Strict mode: a test that can't run here fails instead of skipping.
container-check: image
	mkdir -p build/home
	$(CONTAINER_RUN) $(AS_USER) env BURROW_STRICT_TESTS=1 xvfb-run -a dbus-run-session -- make check

# The app checks: fidelity (§17), the layout probe (WIN-04) and the
# accessibility audit (ED-23), each on a virtual display of its own. Run them
# where Xvfb and dbus exist: `make container-ui` runs them all, and
# container-fidelity, container-layout and container-a11y run one kind.
#
# Each run-* target is one launch of the app, with its own HOME, log and
# display, so any of them can run at the same time. They expect the binary to
# be built already; the ci-* targets build it once and then start them.
# How many run at once:
UI_JOBS ?= $(shell nproc)
# -k runs every check even if one fails; -Otarget keeps their output apart.
UI_MAKE = $(MAKE) -k -j$(UI_JOBS) -Otarget --no-print-directory
# -d lets Xvfb pick a free display itself: -a can hand two simultaneous
# starts the same number.
XVFB := xvfb-run -d -s '-screen 0 1100x1100x24'

FIDELITY_DIR := build/fixtures
# Slowest first, so a long file isn't left running alone at the end.
FIDELITY_FILES := $(FIDELITY_DIR)/long-5000.md $(FIDELITY_DIR)/r1.md docs/spike/home-server.md \
	$(FIDELITY_DIR)/spacing.md $(FIDELITY_DIR)/eof-callout.md $(FIDELITY_DIR)/eof-quote.md
FIDELITY_RUNS := $(patsubst %,run-fidelity-%,$(basename $(notdir $(FIDELITY_FILES))))

# Everything the app writes goes under build/fidelity-home, never $(HOME).
FIDELITY_HOME := $(CURDIR)/build/fidelity-home
# A hang guard per file, in seconds, not a check: three times the slowest
# fixture (long-5000, 273 s on the GitHub runner), rounded up to a minute.
FIDELITY_TIMEOUT ?= 840

.PHONY: ci-binary ci-fixtures run-layout run-a11y $(FIDELITY_RUNS)

ci-binary:
	mkdir -p build
	$(CARGO) build --release --locked -p burrow

ci-fixtures:
	$(CARGO) run -q --locked -p burrow-core --example fixtures -- $(FIDELITY_DIR)

$(FIDELITY_RUNS): run-fidelity-%:
	@home=$(FIDELITY_HOME)/$*; log=build/fidelity-$*.log; \
	mkdir -p $$home/config/gtk-4.0 $$home/data $$home/state $$home/cache; \
	printf '[Settings]\ngtk-decoration-layout=:close\n' > $$home/config/gtk-4.0/settings.ini; \
	rc=0; t0=$$(date +%s); \
	$(XVFB) env GDK_BACKEND=x11 NO_AT_BRIDGE=1 GSK_RENDERER=cairo \
		XDG_CONFIG_HOME=$$home/config XDG_DATA_HOME=$$home/data \
		XDG_STATE_HOME=$$home/state XDG_CACHE_HOME=$$home/cache \
		TZ=$${TZ:-UTC} timeout $(FIDELITY_TIMEOUT) dbus-run-session -- \
		$(TARGET_DIR)/release/burrow --fidelity $(filter %/$*.md,$(FIDELITY_FILES)) > $$log 2>&1 || rc=$$?; \
	t1=$$(date +%s); \
	pass=$$(grep -c '^PASS' $$log); nfail=$$(grep -c '^FAIL' $$log); skip=$$(grep -c '^SKIP' $$log); \
	echo "$*: $$pass pass, $$nfail fail, $$skip skip, $$((t1 - t0)) s"; \
	if [ $$rc -ne 0 ] || [ $$nfail -ne 0 ] || [ $$pass -eq 0 ]; then \
		echo "$*: FAILED (exit $$rc)"; grep '^FAIL' $$log; tail -n 40 $$log; exit 1; \
	fi

# The layout probe and the audit run on a copy of the sample vault, in a
# throwaway HOME under build/, and fail on the app's exit status.
SAMPLE_VAULT := tools/xvfb/vaults/Notes
# A hang guard, in seconds, not a check.
PROBE_TIMEOUT ?= 600

# Sets up $(1) as a throwaway HOME holding a copy of the sample vault as the
# last vault, with the window's close button as its only decoration.
define probe_home
rm -rf $(1); mkdir -p $(1)/config/glib-2.0/settings $(1)/config/gtk-4.0 $(1)/data $(1)/state $(1)/cache
cp -r $(SAMPLE_VAULT) $(1)/Notes
printf '[Settings]\ngtk-decoration-layout=:close\n' > $(1)/config/gtk-4.0/settings.ini
printf "[tech/benpaulsen/Burrow]\nlast-vault='%s'\nrecent-vaults=['%s']\n" $(1)/Notes $(1)/Notes > $(1)/config/glib-2.0/settings/keyfile
endef

LAYOUT_HOME := $(CURDIR)/build/layout-home
A11Y_HOME := $(CURDIR)/build/a11y-home

run-layout:
	$(call probe_home,$(LAYOUT_HOME))
	$(XVFB) env GDK_BACKEND=x11 NO_AT_BRIDGE=1 GSK_RENDERER=cairo \
		HOME=$(LAYOUT_HOME) XDG_CONFIG_HOME=$(LAYOUT_HOME)/config XDG_DATA_HOME=$(LAYOUT_HOME)/data \
		XDG_STATE_HOME=$(LAYOUT_HOME)/state XDG_CACHE_HOME=$(LAYOUT_HOME)/cache GSETTINGS_BACKEND=keyfile \
		TZ=$${TZ:-UTC} BURROW_LAYOUT_PROBE=1 timeout $(PROBE_TIMEOUT) dbus-run-session -- \
		$(TARGET_DIR)/release/burrow > build/layout.log 2>&1; rc=$$?; \
		grep -E '^LAYOUT(: FAIL| PROBE)' build/layout.log; \
		[ $$rc -eq 0 ] || { echo "layout probe FAILED (exit $$rc)"; tail -n 40 build/layout.log; exit 1; }

# The audit needs the accessibility bridge, so there is no NO_AT_BRIDGE here.
run-a11y:
	$(call probe_home,$(A11Y_HOME))
	$(XVFB) env GDK_BACKEND=x11 GSK_RENDERER=cairo \
		HOME=$(A11Y_HOME) XDG_CONFIG_HOME=$(A11Y_HOME)/config XDG_DATA_HOME=$(A11Y_HOME)/data \
		XDG_STATE_HOME=$(A11Y_HOME)/state XDG_CACHE_HOME=$(A11Y_HOME)/cache GSETTINGS_BACKEND=keyfile \
		TZ=$${TZ:-UTC} BURROW_A11Y_AUDIT=1 BURROW_A11Y_RUN=vault timeout $(PROBE_TIMEOUT) dbus-run-session -- \
		python3 -I tools/xvfb/a11y-audit.py -- $(TARGET_DIR)/release/burrow > build/a11y.log 2>&1; rc=$$?; \
		grep -E '^A11Y: (FAIL|LIMIT)|^A11Y AUDIT' build/a11y.log; \
		[ $$rc -eq 0 ] || { echo "accessibility audit FAILED (exit $$rc)"; tail -n 40 build/a11y.log; exit 1; }

ci-ui: ci-binary ci-fixtures
	$(UI_MAKE) $(firstword $(FIDELITY_RUNS)) run-a11y run-layout $(wordlist 2,99,$(FIDELITY_RUNS))

ci-fidelity: ci-binary ci-fixtures
	$(UI_MAKE) $(FIDELITY_RUNS)

ci-layout: ci-binary
	$(UI_MAKE) run-layout

ci-a11y: ci-binary
	$(UI_MAKE) run-a11y

# These keep the image's user: their runs write only under build/.
container-ui container-fidelity container-layout container-a11y: CONTAINER_USER =
container-ui container-fidelity container-layout container-a11y: container-%: image
	$(CONTAINER_RUN) make ci-$* UI_JOBS=$(UI_JOBS)

# Removes Burrow's own crates from the build cache and keeps the
# dependencies. CI does this before saving the cache, since every commit
# rebuilds Burrow anyway.
ci-prune:
	$(CARGO) clean --locked -p burrow -p burrow-core
	$(CARGO) clean --locked --release -p burrow -p burrow-core

container-prune: CONTAINER_USER =
container-prune: image
	$(CONTAINER_RUN) make ci-prune

clean:
	rm -rf build dist vendor
