# Contributing to Blaze-SolarEvolution

Thanks for helping improve Blaze-SolarEvolution. This guide covers the basics for reporting bugs, requesting features, and opening pull requests.

## Before you start

- Search existing issues first to avoid duplicates.
- For security problems, follow [SECURITY.md](SECURITY.md) instead of opening a public issue.
- Check [README.md](README.md) and the `docs/` folder for current build and usage instructions.

## Reporting bugs

Open a bug report using the issue template and include:

- Blaze-SolarEvolution version or ISO/build identifier
- Base system (Debian/Fedora variant) and hardware, if relevant
- Steps to reproduce, expected behavior, and actual behavior
- Logs or screenshots, with secrets and personal data removed

## Requesting features

Open a feature request using the issue template. Explain the problem the feature solves, who it helps, and any alternatives you considered.

## Pull requests

1. Fork the repository and create a topic branch from `main`.
2. Keep each pull request focused on one change.
3. Match the existing style of the files you touch; keep shell scripts POSIX-friendly where they already are, and quote variables.
4. Run the relevant checks for your change (for example the tests under `tests/`) and say in the pull request what you ran — or honestly note what you could not run.
5. Update documentation when behavior, setup, or usage changes.
6. Fill in the pull request template, link the related issue, and note any compatibility or migration impact.

## Commit messages

Use a short imperative summary, for example `docs: add contributing guide` or `fix: quote path in build script`. Explain the why in the body when it is not obvious.
