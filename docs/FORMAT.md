# On-disk format, version 1 (kept in sync with SPEC §6)

Implemented in M1: `.butler/FORMAT` (`butler-repo 1`), `HEAD`, `config.toml`, `refs/`, `objects/loose/<aa>/<rest>`, `logs/refs.log`, `tmp/`, `repo.lock`.

- Object id: BLAKE3(`tag` || 0x00 || bytes), 64 hex characters. Chunk bytes are raw; other objects are deterministic CBOR (keys sorted bytewise).
- Loose object file: one flag byte (0 raw, 1 zstd level 3), then payload. Compression is kept only when it saves 5 % or more.
- Tags in use: `chunk`, `blob` (BlobManifest), `tree`, `commit`.
- Unknown CBOR fields are kept on read and re-written.
- `FORMAT` is written last by `init`; a folder without it is not a repository.

Not yet implemented: packs, `index.bin`, `locks.json`, `audit.log`, `cache/` (later milestones).
