.PHONY: build test run install clean release-patch release-minor release-major release-auto

build:
	cargo build --release

test:
	cargo test

run:
	cargo run --release

install: build
	cargo install --path . --force

clean:
	cargo clean

release-patch: test
	python3 scripts/bump-version.py patch
	@ver=$$(grep -m1 '^version' Cargo.toml | sed -E 's/.*"([^"]+)".*/\1/'); \
	git add Cargo.toml Cargo.lock CHANGELOG.md AGENTS.md README.md && \
	git commit -m "chore(release): v$$ver" && \
	git tag "v$$ver" && \
	echo "Tagged v$$ver. Run: git push origin main --follow-tags"

release-minor: test
	python3 scripts/bump-version.py minor
	@ver=$$(grep -m1 '^version' Cargo.toml | sed -E 's/.*"([^"]+)".*/\1/'); \
	git add Cargo.toml Cargo.lock CHANGELOG.md AGENTS.md README.md && \
	git commit -m "chore(release): v$$ver" && \
	git tag "v$$ver" && \
	echo "Tagged v$$ver. Run: git push origin main --follow-tags"

release-major: test
	python3 scripts/bump-version.py major
	@ver=$$(grep -m1 '^version' Cargo.toml | sed -E 's/.*"([^"]+)".*/\1/'); \
	git add Cargo.toml Cargo.lock CHANGELOG.md AGENTS.md README.md && \
	git commit -m "chore(release): v$$ver" && \
	git tag "v$$ver" && \
	echo "Tagged v$$ver. Run: git push origin main --follow-tags"

release-auto: test
	python3 scripts/bump-version.py auto
	@ver=$$(grep -m1 '^version' Cargo.toml | sed -E 's/.*"([^"]+)".*/\1/'); \
	git add Cargo.toml Cargo.lock CHANGELOG.md AGENTS.md README.md && \
	git commit -m "chore(release): v$$ver" && \
	git tag "v$$ver" && \
	echo "Tagged v$$ver. Run: git push origin main --follow-tags"
