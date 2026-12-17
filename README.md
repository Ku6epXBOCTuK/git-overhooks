# goh — Git OverHooks

goh runs Git hooks from several sources in a strict order. It works for all
repositories of the user and does not break existing hooks.

## Idea

Git uses one global hook folder set by `core.hooksPath`. goh puts its wrappers
there. When a hook fires, goh runs scripts in this order: **global → Husky →
`.git-hooks` → native `.git/hooks`**. A non-zero exit code stops the chain and
returns to Git.

Three built-in checks run in `pre-commit`: formatting, comment rules, and the
ASCII check for tests. Command help and source code describe their behavior. See
the links below.

## Install

You need Rust and `just`.

```sh
just install
```

The command builds and installs the `goh` binary. It creates the structure in
`~/.config/goh`, the hook wrappers, and sets
`git config --global core.hooksPath`. If the path is already in use,
`goh install` warns you. `goh install --force` saves the old path.
`goh uninstall` restores it.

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
goh comments                 # report comment problems
goh comments --staged        # check staged files only
goh ascii                    # check test names and messages for ASCII
goh ignore comments          # disable one check for the current repository
goh ignore --list            # show ignore rules
```

## Where to read current information

Detailed rules, flags, and the config format are in command help. The help is
built from the source code, so it stays in sync with the code.

- `goh comments --help`: checked files, comment rules, documentation, ignore
  files, config, exit code. Text:
  [`src/commands/comments_help.txt`](src/commands/comments_help.txt).
  Implementation: [`src/comments/`](src/comments/). Defaults:
  [`src/comments/config.rs`](src/comments/config.rs).
- `goh ascii --help`: what the ASCII check covers. Text:
  [`src/commands.rs`](src/commands.rs).
- `goh ignore --help` and `goh unignore --help`: repository keys, folders,
  checks. Text: [`src/commands.rs`](src/commands.rs).
- `goh install --help`, `goh uninstall --help`, `goh check --help`: install,
  remove, diagnose.
- `goh run --help`: manual hook run, arguments, available sources.
- `goh commit --help`: conventional header, arguments, hooks, exit code.
- `goh auto --help`: syntax tree staging rules, fallback, exit code.
- Hook order and the list of built-in checks: [`src/hooks.rs`](src/hooks.rs).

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

## Add your own hook

Put a POSIX script in the folder for the hook, for example
`~/.config/goh/hooks.d/pre-push.d/publish.sh`. Files in one folder run in
alphabetical order; number prefixes set the order.

The sources run in this order: global, working copy, project, Husky,
`.git-hooks`, native `.git/hooks`.

- Global: `~/.config/goh/hooks.d/<hook>.d/` — every repository.
- Working copy: `.git/.git-overhooks/<hook>.d/` — this checkout only.
- Project: `.git-overhooks/<hook>.d/` — commit scripts here to share them.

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
