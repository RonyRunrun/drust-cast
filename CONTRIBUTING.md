# Contributing to Drust Cast

Thank you for your interest in contributing to **Drust Cast**!

## Reporting Bugs
1. Reproduce the issue in Drust Cast.
2. Open **Settings → Diagnostics & Error Report** and click **Copy Report**.
3. Open a new [GitHub Issue](https://github.com/RonyRunrun/drust-cast/issues) with:
   - Your Windows version & Android device model / Android version
   - Connection mode (USB or Wi-Fi)
   - Steps to reproduce & the copied diagnostic report

## Submitting Pull Requests
1. Fork the repository and create a feature/fix branch from `main`.
2. Keep changes focused and modular.
3. Run tests and verify a clean release build before opening a PR:
   ```powershell
   cargo test
   cargo build --release
   ```
4. Submit a clear Pull Request describing what changed and why.

## License
By contributing, you agree that your contributions will be licensed under the **Apache License, Version 2.0** (see [LICENSE](./LICENSE)).
