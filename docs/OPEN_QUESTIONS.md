# Open questions

SPEC §17 Q1 to Q6 stay open. Defaults apply.

- M0: crates have no `license` field until Q1 is answered; `deny.toml` ignores private workspace crates.
- M0: `butler --version` uses hand-rolled args, not `clap`, to avoid an unverified dependency.

## Answered 2026-12-19
- Q1 licence: MIT OR Apache-2.0 since 2026-12-21 (was proprietary). Q2 name is Butler: I renamed `aivc` to `butler` everywhere (binary, crates, `.butler/`, `.butlerattributes`, `butler.changeset/1`). Assumption: "Butler" means the whole product name, not only the display name. Say if you want the binary or the on-disk names different.
- Q3 HTTP server later: Transport trait stays clean. Q4 en, hi, ta in M11.
- Still open: Q5 (three real files for the M4 manual check), Q6 (DWG: default is external adapter later).
