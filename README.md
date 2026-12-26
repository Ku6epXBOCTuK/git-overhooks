# goh - Git OverHooks

goh runs Git hooks from several sources in a strict order. It works for all
repositories of the user and does not break existing hooks.

## Idea

Git uses one global hook folder set by `core.hooksPath`. goh puts its wrappers
there. When a hook fires, goh runs scripts in this order: **global -> Husky ->
`.git-hooks` -> native `.git/hooks`**. A non-zero exit code stops the chain and
returns to Git.

Two built-in checks run in `pre-commit`: comment rules (`goh-comments`) and the
ASCII check for tests (`goh-ascii`). The built-in `tasks` action runs in
`post-commit` and closes tracker tasks when its endpoint is configured.
Formatting is not built into goh: add a pre-commit user script for rustfmt,
biome and `goh-blank`, then check `git diff`. Command help and source code
describe their behavior. See the links below.

## Install

You need Rust, Node.js and `just`.

```sh
just install
```

The command builds and installs the `goh`, `goh-comments`, `goh-ascii` and
`goh-blank` binaries. It creates the structure in `~/.config/goh`, the hook
wrappers, and sets `git config --global core.hooksPath`. The standalone check
binaries use the same `~/.config/goh/goh.toml` and `.gohignore` files. If the
path is already in use, `goh install` warns you. `goh install --force` saves the
old path. `goh uninstall` restores it.

## Basic use

```sh
goh install                  # install the hooks
goh uninstall                # remove the hooks and restore the old core.hooksPath
goh uninstall --remove-files # also remove ~/.config/goh
goh init-repo                # create local hook folders in this repository
goh check                    # check that core.hooksPath points to goh
goh fix-perms                # add exec bits to hook scripts (Unix)
goh run pre-commit           # run the hook chain without a commit
goh commit fix "bug" parser  # create a conventional commit through git
goh auto                     # stage mechanical changes by syntax tree
goh-comments                 # report comment problems
goh-comments --staged        # check staged files only
goh-comments --write         # rewrite keywords and cut long blocks
goh-ascii                    # check test names and messages for ASCII
goh-blank                    # check blank lines between code blocks
goh-blank --write            # normalize blank lines in the working tree
goh ignore comments          # disable one built-in for the current repository
goh ignore tasks             # disable tracker task closing in this repository
goh ignore --list            # show ignore rules
```

## Aliases

Set command shortcuts in the user config `~/.config/goh/goh.toml`:

```toml
[aliases]
comments = "goh-comments"
ascii = "goh-ascii"
blank = "goh-blank"
fix = "goh commit fix"
```

An alias name is any command that is not a built-in `goh` subcommand. Its value
is split on whitespace into command words; all arguments after the alias name
are appended unchanged. `goh comments --staged` runs `goh-comments --staged`,
and `goh fix "bug" parser --amend` runs `goh commit fix "bug" parser --amend`.

The alias inherits stdin, stdout and stderr and returns its exit code, so
redirects in the caller's shell behave the same as a direct call. Aliases do not
run through a shell: pipes, redirects and variables belong in the caller's
command, not in the alias value. An alias value must not call the same alias
again.

## Where to read current information

Detailed rules, flags, and the config format are in command help. The help is
built from the source code, so it stays in sync with the code.

- `goh-comments --help`: checked files, comment rules, documentation, ignore
  files, config, exit code. Text:
  [`crates/goh-comments/src/comments_help.txt`](crates/goh-comments/src/comments_help.txt).
  Implementation: [`crates/goh-comments/src/`](crates/goh-comments/src/).
  Defaults:
  [`crates/goh-comments/src/comments/config.rs`](crates/goh-comments/src/comments/config.rs).
- `goh-ascii --help`: what the ASCII check covers. Text:
  [`crates/goh-ascii/src/lib.rs`](crates/goh-ascii/src/lib.rs).
- `goh-blank --help`: languages, grouping rules, comments and modes. Text:
  [`crates/goh-blank/src/lib.rs`](crates/goh-blank/src/lib.rs).
- `goh ignore --help` and `goh unignore --help`: repository keys, folders,
  built-ins. Text: [`src/commands/ignore.rs`](src/commands/ignore.rs).
- `goh install --help`, `goh uninstall --help`, `goh check --help`: install,
  remove, diagnose.
- `goh run --help`: manual hook run, arguments, available sources.
- `goh commit --help`: conventional header, arguments, hooks, exit code.
- `goh auto --help`: syntax tree staging rules, fallback, exit code.
- Hook order and the list of built-ins: [`src/hooks.rs`](src/hooks.rs).
- Tracker task closing: [`src/tracker/mod.rs`](src/tracker/mod.rs).

## Auto-close tracker tasks

The built-in `tasks` action runs in `post-commit` and sends one authenticated
POST to the xboct-log hook endpoint. Set the endpoint in the user config
`~/.config/goh/goh.toml`:

```toml
[tracker]
url = "http://127.0.0.1:<port>/api/hook"
```

Use the port of the running xboct-log instance. Plain `http://` is accepted only
for loopback hosts (`localhost`, `127.0.0.0/8`, `::1`); a non-loopback endpoint
must use `https://`. Tracker settings cannot be set in a repository `goh.toml`;
a `[tracker]` section there is a configuration error. Without `url` the action
is disabled and makes no request. `goh ignore tasks` disables it for a
repository.

Each project has its own hook token. Create it in xboct-log with
`webhook_tokens_create`, then store it in `~/.config/goh/credentials.toml`
outside any repository:

```toml
[tracker.tokens]
"github.com/acme/demo" = "<project hook token>"
```

The key is the repository remote normalized to lower-case `host/owner/name`. Use
the same key format as the xboct-log project `repo`. Keep the file readable only
by your user (`chmod 600` on Unix). The token value is shown once by the server
and is stored only as a hash there. Never commit the token or put it in a URL.

`XBOCT_LOG_HOOK_TOKEN` overrides the file token for one invocation; use it for
CI or during token rotation. A present but invalid environment value is an
error. The credentials file is read only when a commit actually closes tasks. A
missing token is reported with the expected normalized repository key and no
request is sent.

Mark tasks to close in the commit message with a closing word and full task ids
or `#NUMBER` references to tasks of the project selected by the remote
(`closes`, `close`, `fixes`, `fix`, `resolves` or `resolve`; case does not
matter, a colon is optional, references are separated by commas, spaces or
`and`):

```text
feat(parser): handle empty input (closes #3, #4)

Fixes GOH-3, LOG-152 and #5
```

`#3` is sent as the task number `3` and the server resolves it inside the
project selected by the hook token. A plain number without `#` is ignored.

The action reads the message of HEAD and `remote.origin.url`, then posts
`remote`, `tasks` and `reason = "fixed"` with the headers
`Authorization: Bearer <token>` and `x-xboct-client: goh`. The xboct-log server
selects the project by the token and checks that its repository matches
`remote`, so goh does not send a project id. Only tasks mentioned after a
closing word are closed; plain task ids in the message are ignored. A missing
`remote.origin.url` is reported as a warning.

The action does not fail the commit or stop later `post-commit` scripts. A
missing or invalid token, partial failure or unavailable tracker prints a
warning; the server error or connection error is shown without the token. When
the server echoes a token in an error body, goh replaces it before printing. The
task list is sent as one batch, so an unknown task or a task from another
project is rejected for the whole batch by the server.

## Auto staging rules

`goh auto` stages deletions of tracked files and stages package manifests and
lock files whole, including new and renamed ones. `Cargo.toml`, `Cargo.lock`,
`package.json`, `pnpm-lock.yaml`, `package-lock.json` and other known package
files are covered.

For Rust, TypeScript, JavaScript and JSX files it parses syntax trees and stages
changes inside mechanical constructs: call arguments, field path replacements,
imports, declarations with their attributes, existing function attributes,
struct/enum/interface fields, enum variants, type aliases, array elements,
existing destructuring bindings, existing function signatures and identifier
renames. A field path replacement such as `entity.field1` ->
`entity.field2.field1` is staged anywhere in code: review logic and control
flow, not the field passed to a call. Type checks and tests catch a wrong field.

An identifier rename is staged when the old and new names map one-to-one, every
new name is absent from the old file, and every occurrence in the changed region
is updated. Locals, parameters, functions, types and fields are covered.

A single inserted empty line is staged. Empty lines around unscoped changes and
attributes of a new function stay unstaged with their owner. New statements, new
destructuring declarations and their initializers, blocks, conditions,
operators, literals, unparsed macro bodies and deleted statements stay unstaged
for review. Renames to an existing name, shorthand fields, labels, keys and
edits to string or comment text stay unstaged. Macro arguments that parse as
expressions are analyzed like ordinary code. Files that do not parse and Svelte,
HTML and CSS files fall back to line heuristics. Other files, including README
and ordinary text files, stay unstaged for review.

## Format before commit

goh has no built-in formatter. Add a pre-commit script in
`~/.config/goh/hooks.d/pre-commit.d/00-format.sh` (or in the repository hook
folder). It runs before `01-comments.sh` and `02-ascii.sh`, runs rustfmt and
biome, then `goh-blank --write`, then checks `git diff` and exits non-zero when
formatting changed files:

```sh
rustfmt --edition 2024 $(git diff --cached --name-only --diff-filter=ACM -- '*.rs')
biome format --write .
goh-blank --write
git diff --exit-code
```

Use `goh-blank --check` to report spacing differences without rewriting files,
and `goh-blank --staged` to read the staged content from the git index.

Consecutive imports, bodyless module declarations, constant and static items,
`let` statements and simple statements keep the blank-line grouping you wrote:
no blank line stays tight, one or more collapse to one. Hard syntax boundaries
get one blank line. `goh-blank --help` lists all rules.

## Add your own hook

Put a POSIX script in the folder for the hook, for example
`~/.config/goh/hooks.d/pre-push.d/publish.sh`. Files in one folder run in
alphabetical order; number prefixes set the order.

The sources run in this order: global, working copy, project, Husky,
`.git-hooks`, native `.git/hooks`.

- Global: `~/.config/goh/hooks.d/<hook>.d/` - every repository.
- Working copy: `.git/.git-overhooks/<hook>.d/` - this checkout only.
- Project: `.git-overhooks/<hook>.d/` - commit scripts here to share them.

Run `goh init-repo` to create the two repository folders. `goh run --help` lists
all sources with their paths.

On Unix, run `goh fix-perms` after you add a script. To fix scripts in another
folder, pass that folder, for example `goh fix-perms .git-overhooks`. The
command keeps read and write bits and does not follow symlinks. On Windows, no
permission change is needed.

## Development

```sh
just dev             # cargo run -- install -vvvv (no global install)
just git-show-hooks  # show the current core.hooksPath
pnpm run post-check  # comments + format + check
```

On Windows, run `rustup target add x86_64-unknown-linux-gnu` once before
`pnpm run post-check`.

## License

MIT. See [LICENSE](LICENSE).
