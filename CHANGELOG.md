# Changelog
All notable changes to this project will be documented in this file. See [conventional commits](https://www.conventionalcommits.org/) for commit guidelines.

- - -
## [v0.12.0](https://github.com/Ku6epXBOCTuK/git-overhooks/compare/05c5db8c1c7ac0df53a15eb1fe2460a43a788628..v0.12.0) - 2026-12-26
#### Features
- add configurable aliases - ([05c5db8](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/05c5db8c1c7ac0df53a15eb1fe2460a43a788628)) - Ku6epXBOCTuK

- - -

## [v0.11.0](https://github.com/Ku6epXBOCTuK/git-overhooks/compare/baa102ed9acef205f1f5ed0c7ba3a7f8bf111389..v0.11.0) - 2026-12-20
#### Features
- (**blank**) add syntax-aware blank line formatter - ([baa102e](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/baa102ed9acef205f1f5ed0c7ba3a7f8bf111389)) - Ku6epXBOCTuK
#### Style
- format via goh-blank - ([b66e510](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/b66e5107643110021498caa24234876a46dc05c3)) - Ku6epXBOCTuK

- - -

## [v0.10.0](https://github.com/Ku6epXBOCTuK/git-overhooks/compare/f601d7ceb1ab85b86c1c56685e74a5b1d8d9d53f..v0.10.0) - 2026-12-19
#### Features
- (**hook**) authenticate task closing with project hook token - ([41b49a6](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/41b49a600811447c371f400e30e658d74e06f12d)) - Ku6epXBOCTuK
#### Refactoring
- split goh into core and standalone check crates - ([ce94514](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/ce945143654b92e7132e2c45d1fdaee1b1ee4397)) - Ku6epXBOCTuK

- - -

## [v0.9.1](https://github.com/Ku6epXBOCTuK/git-overhooks/compare/e605cff049c82c97ffa2429da88a413530c17976..v0.9.1) - 2026-12-18
#### Bug Fixes
- (**auto**) scope syntax node pairs to the git hunk - ([2937cb5](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/2937cb533e208d8773f114e4e9988a0f797b1816)) - Ku6epXBOCTuK
- (**auto**) avoid staging unchanged imports after hunk deletion - ([73703f8](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/73703f815c0462f152b807d94e893fde2913947a)) - Ku6epXBOCTuK
- (**staging**) stage mechanical edits together with formatting - ([e605cff](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/e605cff049c82c97ffa2429da88a413530c17976)) - Ku6epXBOCTuK

- - -

## [v0.9.0](https://github.com/Ku6epXBOCTuK/git-overhooks/compare/957d9199863458aef58fd2a7c816a27c81ab3a2b..v0.9.0) - 2026-12-18
#### Features
- (**hooks**) close tracker tasks after commits - ([6705a96](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/6705a96d723f6bcaec779bf3a91be3af6f1b2508)) - Ku6epXBOCTuK
#### Refactoring
- (**lints**) enforce shared Rust lint profile - ([957d919](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/957d9199863458aef58fd2a7c816a27c81ab3a2b)) - Ku6epXBOCTuK
- (**modules**) split oversized files by responsibility - ([de18d23](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/de18d233091f8ceedf0cf34e2e9fc052a4a04cfa)) - Ku6epXBOCTuK

- - -

## [v0.8.0](https://github.com/Ku6epXBOCTuK/git-overhooks/compare/9119032b7af2c9fa4c918048989e9b02de58ab4a..v0.8.0) - 2026-12-17
#### Features
- (**staging**) stage identifier renames in auto - ([a2a0596](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/a2a059627ac0dae21feea50bdb6e3aa0e6fe71a6)) - Ku6epXBOCTuK
#### Bug Fixes
- (**comments**) parse comments with spans and token tags - ([4e34f48](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/4e34f4808f12f3939684ad791866ae4c499894e9)) - Ku6epXBOCTuK
#### Refactoring
- (**hooks**) model scan, exit and runned dependencies with types - ([eada289](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/eada2895e42b3aa9a0311d9bdfa585c6d4f4d721)) - Ku6epXBOCTuK

- - -

## [v0.7.0](https://github.com/Ku6epXBOCTuK/git-overhooks/compare/8fae225a1c448b167eee84718bc7f344ff9bae7f..v0.7.0) - 2026-12-17
#### Features
- (**comments**) add rust-only safety keyword - ([ac965d3](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/ac965d3f4874dc9fcf504202fd785f05265a6a54)) - Ku6epXBOCTuK
#### Bug Fixes
- (**check**) propagate source read errors instead of skipping - ([c33896d](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/c33896ddd1bffe4acf33166167a192911fb05a08)) - Ku6epXBOCTuK
- (**hooks**) preserve foreign core.hooksPath on uninstall - ([902360d](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/902360d3e09f737609865b9aa0e6647838a39b3b)) - Ku6epXBOCTuK
#### Refactoring
- (**auto**) decide staged changes by syntax constructs - ([812d0e1](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/812d0e177dc19387d48ac35a11024dda033e48c0)) - Ku6epXBOCTuK
- (**auto**) split staging pipeline and move lang rules to syntax - ([8fae225](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/8fae225a1c448b167eee84718bc7f344ff9bae7f)) - Ku6epXBOCTuK
- (**syntax**) split language fallback rules - ([cc3a5fc](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/cc3a5fcbd06c108b78842d86ee20dd5a04831086)) - Ku6epXBOCTuK
- (**syntax**) centralize language detection across checks - ([372aeee](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/372aeeef2f19598106d969d030169e1d39d64374)) - Ku6epXBOCTuK

- - -

## [v0.6.0](https://github.com/Ku6epXBOCTuK/git-overhooks/compare/149bd8d7f30fa47a1b39305f1f68ae38c5747f52..v0.6.0) - 2026-12-16
#### Features
- (**auto**) classify mechanical changes with syntax trees - ([149bd8d](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/149bd8d7f30fa47a1b39305f1f68ae38c5747f52)) - Ku6epXBOCTuK
#### Bug Fixes
- (**auto**) stop staging new logic from descructuring and private signatures - ([98f1a26](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/98f1a261d47587f158e305697cdaa42ecde7dde6)) - Ku6epXBOCTuK
- (**auto**) stage coherent hunk edits and analyze macro arguments - ([dd49e0b](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/dd49e0bce5500446d962033eea0b60404b68798e)) - Ku6epXBOCTuK
- (**auto**) stage manifest files whole and handle deletion by path - ([84e9366](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/84e9366e8b4c00ff71a0901bba658aca65403285)) - Ku6epXBOCTuK

- - -

## [v0.5.3](https://github.com/Ku6epXBOCTuK/git-overhooks/compare/fbd7e22ed17fea50dbccba9f18ae983aba6d27d3..v0.5.3) - 2026-12-15
#### Bug Fixes
- (**auto**) stage call arguments containing array literals - ([fbd7e22](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/fbd7e22ed17fea50dbccba9f18ae983aba6d27d3)) - Ku6epXBOCTuK

- - -

## [v0.5.2](https://github.com/Ku6epXBOCTuK/git-overhooks/compare/444b4d68e8f8cdf1b487ded9f338cb543d5ec650..v0.5.2) - 2026-12-15
#### Bug Fixes
- (**auto**) stage function signature changes - ([b86ff7f](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/b86ff7fc5293441c8d10d602861d28004b2d8126)) - Ku6epXBOCTuK
- harden path, comment and staging edge cases - ([444b4d6](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/444b4d68e8f8cdf1b487ded9f338cb543d5ec650)) - Ku6epXBOCTuK

- - -

## [v0.5.1](https://github.com/Ku6epXBOCTuK/git-overhooks/compare/d7525379a35596775520c67d45cb4f52093b497f..v0.5.1) - 2026-12-15
#### Bug Fixes
- (**auto**) stage enum definitions and unify declaration detection - ([d752537](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/d7525379a35596775520c67d45cb4f52093b497f)) - Ku6epXBOCTuK

- - -

## [v0.5.0](https://github.com/Ku6epXBOCTuK/git-overhooks/compare/a0ede60f574279e5ecc90f2ee709cc83426845d1..v0.5.0) - 2026-12-15
#### Features
- (**auto**) stage struct definitions with attributes - ([3f13930](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/3f13930d98a4e86322152ddb202d0b5213d29844)) - Ku6epXBOCTuK
- (**auto**) stage mechanical hunks with goh auto - ([a0ede60](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/a0ede60f574279e5ecc90f2ee709cc83426845d1)) - Ku6epXBOCTuK

- - -

## [v0.4.0](https://github.com/Ku6epXBOCTuK/git-overhooks/compare/7f223396c6479b133d050f452ffd7bb748c697e8..v0.4.0) - 2026-12-06
#### Features
- (**commands**) add conventional commit command - ([7f22339](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/7f223396c6479b133d050f452ffd7bb748c697e8)) - Ku6epXBOCTuK

- - -

## [v0.3.0](https://github.com/Ku6epXBOCTuK/git-overhooks/compare/a59e7ae70a8c4a322e05c51a7a2bea78e772de26..v0.3.0) - 2026-12-05
#### Features
- (**hooks**) add local hook sources and init-repo command - ([a59e7ae](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/a59e7ae70a8c4a322e05c51a7a2bea78e772de26)) - Ku6epXBOCTuK

- - -

## [v0.2.0](https://github.com/Ku6epXBOCTuK/git-overhooks/compare/befe3bac3da5099d44a53c6cce81ae0f3bfe64cc..v0.2.0) - 2026-12-05
#### Features
- (**hooks**) add fix-perms command and non-executable warning - ([ff76a36](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/ff76a36e6b4f921a6c89e708e109a6f182c9eae4)) - Ku6epXBOCTuK
- (**hooks**) add core.hookPath diagnostics and restore - ([94175bf](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/94175bf55fea7059b9cbeaab537be97c67116fc6)) - Ku6epXBOCTuK
- replace hidden hook with manual run - ([90456e6](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/90456e6307b4fb72c06fab3cb15819446f956ced)) - Ku6epXBOCTuK
#### Bug Fixes
- (**comments**) clarify doc-comment report hint - ([c1758c1](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/c1758c1d30a6d1cfd6c60eba1733c039288aa07e)) - Ku6epXBOCTuK
- check staged files by default - ([befe3ba](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/befe3bac3da5099d44a53c6cce81ae0f3bfe64cc)) - Ku6epXBOCTuK
#### Refactoring
- rename tests-ascii to ascii and centralize check names - ([5125ce9](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/5125ce97a3f42574758b4e05541de5e8e43de526)) - Ku6epXBOCTuK

- - -

## [v0.1.0](https://github.com/Ku6epXBOCTuK/git-overhooks/compare/e5c99b3501aee9ca0700902e5c0068a0cc163791..v0.1.0) - 2026-11-22
#### Features
- (**comments**) check rust documentation for non-ascii - ([b36088f](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/b36088fe3f87c3b2e1936dea1613bd8312fba839)) - Ku6epXBOCTuK
- (**hooks**) dispatch built-in checks in rust instead of shell wrappers - ([ac40426](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/ac4042636531555ab086fb8b99d310a7639ef47a)) - Ku6epXBOCTuK
- add doc_path for jsdocs, add jsdocs keywords - ([5779677](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/577967726231ed0f0a9f472063c8d02f6f416df2)) - Ku6epXBOCTuK
- add ignore folder and ignore warns messages - ([56bd609](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/56bd6090040969269e7da2a3a418c376a87725c7)) - Ku6epXBOCTuK
- add per-repo ignore in global config - ([16db25a](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/16db25ac692380198e7df2b2f0558b8d515596ba)) - Ku6epXBOCTuK
- nested ignore files - ([13382a2](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/13382a279e9a92a4661711741da68333b20f7ce3)) - Ku6epXBOCTuK
- update install, hook, readme - ([559de60](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/559de606c03f1c3f3756e30df9f05654d5460fbb)) - Ku6epXBOCTuK
- add tests ascii command - ([1d33d51](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/1d33d51efdd67b4ca846f131e9cbe00f35524b13)) - Ku6epXBOCTuK
- add tests ascii for rust - ([abbde6e](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/abbde6e811ab229bf7710a9d5b7f8241c7bad499)) - Ku6epXBOCTuK
- add tests ascii for js\ts - ([7cc2592](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/7cc25922004c44ee28bfe941c6799cee56f60254)) - Ku6epXBOCTuK
- all flag check all files, not only tracked - ([d0de299](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/d0de29963fae06fd8eddddf32630ae25b67c578d)) - Ku6epXBOCTuK
- update config and ignore files flow - ([21033e4](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/21033e49fc784c6354e7742043915953fd851318)) - Ku6epXBOCTuK
- parse decorations about keywords - ([4fb95b0](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/4fb95b0d8d0e05b84e3c5b2746be709fcd4d424a)) - Ku6epXBOCTuK
- multiple reports for single comment block - ([bdb2fe4](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/bdb2fe4c6043231c1eaf9daf924d2243afeec65d)) - Ku6epXBOCTuK
- add remove flag, write now only change comments, don't remove - ([2b87737](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/2b87737768b19690475b04d947db62fcec935bb1)) - Ku6epXBOCTuK
- staged now check staged index, instead of staged files - ([fcdc24a](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/fcdc24a1ea04ac3dcd20a14c58dd6edca0a978fb)) - Ku6epXBOCTuK
- add staged flag and default behavior - ([b44b0ab](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/b44b0abb8768bfe4d3111d9f61358f553f714dc9)) - Ku6epXBOCTuK
- add jsdoc parsing and detect - ([fcc1eb8](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/fcc1eb89fdb7fb9eb35d81ce9af0604481d9b8ba)) - Ku6epXBOCTuK
- update comment check notes - ([423bf15](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/423bf15f9df2513274b58eaf9980f50a220c7581)) - Ku6epXBOCTuK
- update comment hook - block comments, svelte\astro\vue blocks - ([085ee7f](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/085ee7fea7f3d0c7637c96e6b479a6a4be90dff9)) - Ku6epXBOCTuK
- initial comment clear hook - ([8122d50](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/8122d505fca3bf8dea0014e8e2a29d3690f6ba4e)) - Ku6epXBOCTuK
- add uninstall flow - ([e765111](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/e7651115770627e01f415cb7de624ac08eee044a)) - Ku6epXBOCTuK
- update install flow - ([727c360](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/727c360ad46eb8b2c5dc51a1a3915274a3adc54e)) - Ku6epXBOCTuK
- update hook flow, update install flow - ([e5fb3a3](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/e5fb3a3be23a2902c95312b49c98b26164cf63d1)) - Ku6epXBOCTuK
- add just install script - ([b5bfa6e](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/b5bfa6e40ca166cdf6432a022adf51a7dba8f553)) - Ku6epXBOCTuK
- add commands - ([acb89ad](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/acb89ad98f570e8566b20b0ca628f0016f1d4600)) - Ku6epXBOCTuK
#### Bug Fixes
- (**comment**) support configurable and case-insensitive tool directives - ([dbde81b](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/dbde81b61e3cc1d590591777d8954760d2bbe1d0)) - Ku6epXBOCTuK
- (**comments**) require public declaration for rust doc blocks - ([43c3cca](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/43c3cca65644b9c4dda038405fdf08f7630c8798)) - Ku6epXBOCTuK
- (**comments**) require declaration attachment for JSDoc blocks - ([576ae9f](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/576ae9ffdd76f2eea127212507e4340ca1706d4e)) - Ku6epXBOCTuK
- (**hooks**) resolve goh binary at runtime instead of baking absolute path - ([95bcc7f](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/95bcc7f4bdb0b4ea35a2ea5d0a4b1fd45423b13b)) - Ku6epXBOCTuK
- omit keyword suffix in non-ascii report when no keyword - ([3afd557](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/3afd557aeaa31a329ec619135a7b878a4082b7e8)) - Ku6epXBOCTuK
- make comments lint-clean, update justfile to use CARGO_HOME - ([ea5d796](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/ea5d796259e5622038f8df91f361f53377b9f370)) - Ku6epXBOCTuK
- skip describe methods if not test (zod and etc) - ([8586e88](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/8586e884be84824ce2281d45f8537a06da52c258)) - Ku6epXBOCTuK
- comments and tests now check not only utf-8, add build artefacts - ([8cdb268](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/8cdb2682b1e554f3030b7693ee92c56ea9c2bc6f)) - Ku6epXBOCTuK
- update git tests - leak git username and email - ([8a0a229](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/8a0a229ca8a700432e14c8dab8044d3c440bf19d)) - Ku6epXBOCTuK
- parse strings for skip comments in them - ([e92b7f3](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/e92b7f3d87030241d14b92d8a39e5c3706ce1b87)) - Ku6epXBOCTuK
- update help description - ([72bb185](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/72bb185bdaba1fab6600706ed9a6b23dddca1ec4)) - Ku6epXBOCTuK
- update report messages - ([0cad6b9](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/0cad6b96a830b55906e7d7d5fbeea0a9e23dc0d8)) - Ku6epXBOCTuK
- update cut lines texts - ([d7b27b6](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/d7b27b64ce512d625a3f6f41f8c651a1a7574cc9)) - Ku6epXBOCTuK
- remove stage checks - ([2ceb328](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/2ceb3284850d447c2326fd05eb43f789a79fa7f1)) - Ku6epXBOCTuK
- clippy issues - ([74f0baa](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/74f0baa0432c56bb32192dc073b49af91ce3b657)) - Ku6epXBOCTuK
- rename bin file - ([2cd24e5](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/2cd24e56ee2b93f7dced3a0ae977ab1d29adfa91)) - Ku6epXBOCTuK
#### Refactoring
- (**comments**) extract documentation classification into doc module - ([1ce8726](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/1ce872611603bf1ecc5de9e42079aaba0737face)) - Ku6epXBOCTuK
- common walk and ignore funtions - ([8b5c109](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/8b5c109c9051a18f07d5dee6d6cc34b68b0a784d)) - Ku6epXBOCTuK
- fix clippy warns - ([f4155ad](https://github.com/Ku6epXBOCTuK/git-overhooks/commit/f4155ad8c0cf8a6ddb9e20b47f3f027a01d6fd4f)) - Ku6epXBOCTuK

- - -

Changelog generated by [cocogitto](https://github.com/cocogitto/cocogitto).