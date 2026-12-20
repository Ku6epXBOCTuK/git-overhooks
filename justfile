cargo_bin := env_var("CARGO_HOME") + "/bin/goh.exe"

install:
	cargo install --path . --force
	cargo install --path crates/goh-comments --force
	cargo install --path crates/goh-ascii --force
	cargo install --path crates/goh-blank --force
	"{{cargo_bin}}" install

check:
	cargo fmt --all
	cargo clippy --workspace --all-targets --all-features -- -D warnings
	cargo clippy --workspace --all-targets --all-features --target x86_64-unknown-linux-gnu -- -D warnings
	cargo test --workspace --all-targets --all-features

dev:
	cargo run -- install -vvvv

git-show-hooks:
	git config --global --get core.hooksPath
