# Contributing to RustBar

Bug reports, ideas and pull requests are welcome. Please be kind: see the [Code of Conduct](CODE_OF_CONDUCT.md).

## Reporting a bug

Open an [issue](https://github.com/ShadowRecovery/RustBar/issues/new/choose) with your Windows version, what you did, what you expected and what happened. A screenshot helps, but check it shows nothing private.

## Changing the code

1. Set up the tools listed under [Build from source](README.md#build-from-source).
2. Make a branch for one change.
3. Run the checks:

   ```powershell
   cargo build --release -p rustbar
   cargo build --release -p rustbar-setup
   cargo test --release
   ```

4. Try it: quit any running RustBar, then run `target\release\rustbar.exe`.
5. Open a pull request that says what changed and how you tried it.

## Style

- Match the code around your change. The project is not fully `rustfmt`-clean, so do not reformat files you are not changing.
- Add a test for logic that can be tested without a window.
- Comments say why, not what.
- Never commit secrets, built programs or paths from your own computer. `bash scripts/check_public_hygiene.sh` checks for these.
