# Contributing

Bug reports and small pull requests are welcome. For anything bigger, open an issue first.

## Before you start

- [README.md](README.md) says how to run Logbook and where the code is.
- [DECISIONS.md](DECISIONS.md) says why things are the way they are. If you change one of those decisions, say so there.
- Set `LOGBOOK_DATA_DIR` to an empty folder while developing, so your real data stays out of it.

## What fits

1. Nothing the user has to log, tag or fill in regularly.
2. Fast and quiet: no badges, no celebration, no nagging.
3. Everything stays on the user's machine, except what their own AI reads with their permission.
4. If git, an AI or a folder is missing, the app still works and says so.
5. The smallest thing that works. Mark a fancier idea with `// FUTURE:`.

## Before you open a pull request

```sh
npm run build
npm test
npm run typecheck
cd src-tauri && cargo fmt --check && cargo clippy --all-targets -- -D warnings
```

- Never edit a migration that has shipped. Add a new one.
- Tests use temporary repos and stand-in programs. They must never need a real login.
- Keep real paths, emails, code and screenshots of your own projects out of the repo.
