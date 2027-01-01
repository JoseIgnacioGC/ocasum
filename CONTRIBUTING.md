# Contributing to Ocasum

Thanks for helping improve Ocasum. Bug reports, translations, and pull requests are welcome.

## Questions and issues

- Use [Discussions](https://github.com/JoseIgnacioGC/ocasum/discussions) for general questions and ideas.
- Use [Issues](https://github.com/JoseIgnacioGC/ocasum/issues) for reproducible bugs and concrete feature requests.

## Local setup

Requirements:

- Windows 10 (22H2+) or Windows 11 (x64)
- Rust toolchain (stable)
- [`just`](https://github.com/casey/just) (optional, recommended)

Common commands from the repository root:

```sh
just build
just ui
cargo test --workspace --locked
```

## Guidelines

- Keep commit messages concise, single-line, and in [Conventional Commits](https://www.conventionalcommits.org/) format (`feat:`, `fix:`, `refactor:`, `docs:`, `chore:`). Release notes are generated automatically from these prefixes.
- Put all UI strings in `ocasum-ui/locales/` (`en-US.yml`, `es.yml`, `ru.yml`, `zh-Hans.yml`) with `en-US.yml` as the fallback.
- Keep `config.toml` schema changes backwards compatible.
- Keep pull requests focused and small.
