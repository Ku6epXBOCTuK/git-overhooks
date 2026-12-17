cargo_bin := env_var("CARGO_HOME") + "/bin/goh.exe"

install:
	cargo install --path . --force
	"{{cargo_bin}}" install

check:
	cargo fmt --all
	cargo clippy --all-targets --all-features -- -D warnings
	cargo clippy --all-targets --all-features --target x86_64-unknown-linux-gnu -- -D warnings
	cargo test --all-targets --all-features

dev:
	cargo run -- install -vvvv

git-show-hooks:
	git config --global --get core.hooksPath
