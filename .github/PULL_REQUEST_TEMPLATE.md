## Summary

Describe what this PR changes and why.

## Related Issue

Closes #

## Checklist

- [ ] `cargo test --workspace --lib` passes
- [ ] Release build succeeds with 0 compiler warnings (`bash scripts/build_all.sh`)
- [ ] Public hygiene check passes (`bash scripts/check_public_hygiene.sh`)
- [ ] Stays 100% per-user (`HKCU`), requires no admin rights, and restores cleanly on uninstall
- [ ] No secrets, binaries, or machine-specific paths included
