# ADR-0001: Rust for the core and CLI

Status: accepted (SPEC §4.1).

Decision: write `butler-core` and the CLI in Rust (stable, edition 2021).

Reason: low and predictable memory with large files, near-C speed for chunking and hashing on all cores, one binary for Windows, Linux and macOS.

External adapters may use any language (SPEC §8.6).
