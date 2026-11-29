.PHONY: build test run install clean

build:
	cargo build --release

test:
	cargo test

run:
	cargo run --release

install:
	cargo install --path . --force

clean:
	cargo clean
