# Working on NeoLOVE

Instructions for coding agents. NeoLOVE is a 2D/3D game engine and editor in Rust. Games
are written in Luau or seven other languages.

## Save progress

Every once in a while, when a piece of work is finished and its checks pass, commit and
push it:

```sh
gh push-all "Say what changed"
```

`push-all` is an alias for `git add -A && git commit -m "$1" && git push`. If `gh` doesn't
know it, run those three commands. It takes **everything** in the folder, and the
repository is **public**, so look first, every time:

1. Run `git status --short`. Every file listed must belong in the repository: source,
   tests, docs, examples and generated files that are tracked.
2. Keep out build output, caches, logs, screenshots, scratch files, downloads and backups.
   Delete the ones you made, and add a rule to `.gitignore` for kinds that come back.
3. Read `git diff` and the new files for passwords, keys, tokens, email addresses and
   paths inside someone's home folder. None of them may be pushed.
4. Leave files you don't recognize alone, and ask about them before pushing.

Don't push code that fails to build. Don't force-push or rewrite pushed commits. If the
push is rejected, run `git pull --rebase`, repeat the checks and push again.

## Checks

```sh
cargo fmt
cargo test
python3 tools/generate_apis.py --check
```

- CI also tests `--features embedded-python,embedded-csharp,vulkan`, and checks an
  exported game (`NEOLOVE_PACKAGED_RUNTIME=1`, `--no-default-features`) and `launcher/`.
- After changing the script API, run `python3 tools/generate_apis.py`. Never edit the
  generated bindings by hand.
- `python3 tools/update_language_downloads.py --latest` updates the runtimes that
  NeoLOVE downloads. Try every language afterwards.
- `docs/writing-documentation.md` says how the manual is organized.
