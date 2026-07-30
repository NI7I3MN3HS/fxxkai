# Changelog

All notable changes to fxxkai are documented in this file.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and the project uses [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.1.0] - 2026-07-29

### Added

- Local-first shell command correction and generation for Bash, Zsh, and Fish.
- Strict OpenAI-compatible structured responses with local risk classification
  and explicit confirmation policy.
- English and Simplified Chinese interaction and configuration.
- Reproducible macOS and static Linux release archives, verified curl
  installation, Homebrew formula generation, and clean owned-state uninstall.

### Install

Use the project bootstrap so archive verification remains mandatory on both
Linux and stock macOS:

```sh
curl --disable --proto '=https' --proto-redir '=https' --tlsv1.2 \
  --location --fail --silent --show-error \
  https://github.com/NI7I3MN3HS/fxxkai/releases/download/v0.1.0/fxxkai-bootstrap.sh |
  sh
```

Or, after the public Tap is available:

```sh
brew install NI7I3MN3HS/tap/fxxkai
```

[Unreleased]: https://github.com/NI7I3MN3HS/fxxkai/compare/v0.1.0...HEAD
[0.1.0]: https://github.com/NI7I3MN3HS/fxxkai/releases/tag/v0.1.0
