# Changelog

All notable changes to Worthweave will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Changed

- Move the website to https://worth-weave.deliberium.ai/ and redirect old bookmarks.
- Update zbus, zvariant and curve25519-dalek and remove the obsolete audit exception.

## [0.3.17] - 2026-12-20

Worthweave now checks that Private AI has the security updates it needs before downloading a model or answering a question.

### Security

- New Rapid-MLX installations require filelock 4.7.0 or later and must pass a dependency compatibility check.
- If Private AI is paused, choose **Settings → Private AI → Update private AI** to repair the installation without changing your model.
- If you run Rapid-MLX separately, restart it after updating.

## [0.3.16] - 2026-12-09

Worthweave can import Robinhood UK monthly statements that contain FX activity or trades pending settlement.

### Added

- **Statement details** show the reported FX and unsettled trade rows and totals in the import confirmation.
- Worthweave keeps those rows with the statement for reference and excludes them from transaction history and return calculations.

## [0.3.15] - 2026-12-09

Worthweave imports Robinhood UK monthly statements for individual brokerage and Stocks and Shares ISA accounts.

### Added

- **Robinhood UK PDF import** records closing positions, cash balances, and supported account activity. The app checks the account type, reconciles statement totals, and skips duplicate activity on re-import.

### Security

- Update the JSON parser to address three RustSec advisories.

## [0.3.14] - 2026-12-07

Worthweave gives portfolio value and pricing coverage a clearer place on the Overview.

### Changed

- **Overview** shows valuation and gain or loss first, with a direct action when prices or exchange rates need attention.
- **Setup** shows the next step as needed and keeps the AI composer in Insights.
- **Navigation and holdings** use a slimmer desktop sidebar, four labelled destinations in narrow windows, and a single holdings toolbar with expandable investment details.

## [0.3.13] - 2026-12-06

Worthweave 0.3.13 refreshes the macOS desktop runtime and frontend dependencies.

### Changed

- Update Tauri to 2.13 and the native file dialog plugin to 2.9, alongside their matching JavaScript packages.
- Refresh frontend libraries and build tools, and update the Node setup action used by CI and macOS releases.

### Security

- Update the remaining development dependency on minimatch to 11.0.10 to address GHSA-3924-r96c-gp9w.

## [0.3.12] - 2026-12-01

Worthweave 0.3.12 updates dependencies and fixes two advisories in Rust libraries used for URL and cookie handling.

### Changed

- Refresh frontend dependencies and update the SHA-2 library to 0.11.3.

### Security

- Upgrade cookie to 0.18.3 and url to 2.5.9 to address RUSTSEC-2026-0594 and RUSTSEC-2026-0592.
- Update the frontend development dependency cross-spawn to 7.1.2 to address GHSA-ghv9-86vm-4v8m.
- Audit the default branch daily and verify dependency usage before applying Rust audit exceptions.

## [0.3.11] - 2026-11-21

Worthweave 0.3.11 updates the desktop runtime and SQLite, and includes the changes prepared for the unpublished 0.3.10 release.

### Changed

- Update the Tauri runtime and JavaScript packages, SQLite bindings (rusqlite 0.43), UUID support, frontend dependencies, and the CI dependency review action.

### Fixed

- Restore local release builds on macOS 27 by preserving symbols in build scripts and procedural macros.

### Security

- Use the patched minimatch 11 line in ESLint while retaining the age 0.11.5 pin and compatibility with existing encrypted backups.

## [0.3.10] - 2026-11-14

Worthweave 0.3.10 refreshes application and build dependencies, reduces exposure to a build-tool advisory, and restores local release builds on macOS 27.

### Changed

- Refresh frontend dependencies (including TanStack Query, Vite, and Tailwind CSS), the SQLite binding (rusqlite 0.42), UUID support, and the CI Rust cache action.

### Fixed

- Keep Cargo from stripping release build scripts and procedural macros, which Xcode 27 toolchains left unloadable and caused local release builds to fail.

### Security

- Update ESLint so its file matching uses the patched minimatch 11 line (GHSA-g3hv-75wg-m249). Remaining build-tool paths through typescript-eslint stay on minimatch 10 until a stable compatible release is available; production dependencies are unaffected.
- Keep age pinned to 0.11.5 to avoid RUSTSEC-2026-0387; encrypted backups retain their existing format.

## [0.3.9] - 2026-11-07

Worthweave 0.3.9 refreshes application and build dependencies and keeps encrypted backups on the audited age 0.11.5 line.

### Changed

- Refresh frontend dependencies, the SQLite binding, and the CI pnpm setup action.

### Security

- Keep age pinned to 0.11.5 because age 0.12 reintroduces crypto-bigint 0.5 (RUSTSEC-2026-0387), and stop Dependabot from proposing age 0.12 until a patched release exists.
- Update browserslist and baseline-browser-mapping in the frontend build tooling to patched releases.

## [0.3.8] - 2026-10-31

Worthweave 0.3.8 fixes dependency security advisories while preserving compatibility with existing encrypted backups, and improves profile-button accessibility.

### Changed

- Refresh frontend, desktop runtime, SQLite, and CI cache dependencies.

### Fixed

- Preserve the profile button's visible label in its accessible name for voice control and screen readers.

### Security

- Pin age to the patched 0.11.5 line to remove the unused P-256 recipient dependency affected by RUSTSEC-2026-0387; passphrase-encrypted backups retain their existing format.
- Update ctutils to a patched release for RUSTSEC-2026-0385.
- Update the desktop updater's ZIP dependency to 9.2.0 and remove the obsolete ZIP advisory exceptions from the Rust audit.

## [0.3.7] - 2026-10-23

Worthweave 0.3.7 refreshes application dependencies and improves the landing page's explanation of portfolio imports and reports.

### Changed

- Clarify the landing page’s advantage over portfolio spreadsheets, show the import-to-report workflow with full-size screenshots, improve typography and readability, and document current broker support, setup requirements, storage and network connections.
- Refresh frontend and Rust dependencies, including the desktop runtime and updater.

### Security

- Update TLS and QUIC dependencies to patched versions. Guard audit exceptions for Windows-only ZIP dependencies by verifying that ZIP is absent from both distributed macOS dependency graphs.

## [0.3.6] - 2026-09-23

Worthweave 0.3.6 values sterling pence quotes correctly so portfolios with GBX positions can show complete totals and equity percentages.

### Fixed

- Convert GBX and GBPENCE prices to pounds at their exact pence ratio when calculating current portfolio value and equity percentages.

## [0.3.5] - 2026-09-23

Worthweave 0.3.5 restores portfolio percentages for IBKR stock holdings such as OPEN.

### Fixed

- Recognize IBKR’s `STK` classification when showing equity portfolio percentages. Warrant positions remain excluded.

## [0.3.4] - 2026-09-23

Worthweave 0.3.4 makes equity concentration easier to see in the Portfolio table and refreshes application dependencies.

### Added

- Show each valued equity holding as a percentage of the complete portfolio beside its name. Warrants and other investment types show no percentage.

### Changed

- Update frontend dependencies, including React, Zod, Vite, and Vitest, and refresh the Rust `uuid` patch release.

## [0.3.3] - 2026-09-17

Worthweave 0.3.3 refreshes application dependencies and fixes a vulnerability in the rustls TLS library.

### Changed

- Update the pinned pnpm release and its GitHub setup action after pnpm marked the previous release as broken.
- Refresh frontend and Rust dependencies, including Tauri plugins, Playwright, and Vitest.

### Security

- Update Rust's TLS stack past a vulnerability that incorrectly accepted TLS 1.3 handshake messages across encryption level boundaries (RUSTSEC-2026-0285).

## [0.3.2] - 2026-08-08

Worthweave 0.3.2 introduces a public project website and makes privacy, setup, market data, returns, backups, and private AI easier to understand without hiding the broker terms users still need.

### Added

- Publish a responsive project website with privacy, feature, product preview, and macOS download information.

### Changed

- Replace implementation-led wording across the website, settings, market data, returns, backups, and private AI setup with clearer everyday language.
- Keep broker-issued credential names available where users must copy them, while adding plain-English setup guidance.

## [0.3.1] - 2026-08-04

Worthweave 0.3.1 makes portfolio results easier to scan and keeps dependency auditing strict without treating an unused optional feature as part of the shipped application.

### Changed

- Show positive portfolio gains in green and losses in red so holding performance is easier to scan.

### Security

- Keep Rust dependency auditing strict while guarding a temporary exception for an unused optional archival dependency.

## [0.3.0] - 2026-07-26

### Added

- Read-only IBKR Flex Web Service connections for single-account CSV Activity Flex Queries, with tokens protected by macOS Keychain.
- Bounded asynchronous IBKR report polling, provider-specific error handling, account-identity validation, and reuse of the existing atomic, idempotent import pipeline.

### Fixed

- Correctly validate mixed IBKR Flex sections without mistaking primary-currency values for additional broker accounts.
- Give every application modal a wider responsive desktop layout and prevent broker synchronisation action labels from wrapping.
- Standardise primary and secondary modal actions at the same 48px control height.

## [0.2.0] - 2026-07-19

### Added

- Read-only Trading 212 API connections for Invest and Stocks and Shares ISA accounts, with account-specific credentials protected by macOS Keychain.
- Resilient daily broker synchronisation on launch, including official history exports, current position snapshots, idempotent imports, visible sync state, and CSV fallback.

### Fixed

- Preserve pending history reports and observe Trading 212 retry windows when the API rate-limits synchronisation requests.
- Accept the `Time (UTC)` column used by Trading 212's live API-generated history exports.

## [0.1.1] - 2026-07-15

### Fixed

- Include the project README in the crates.io package so the crate page displays its documentation.
- Restore production dependency auditing after npm retired the legacy audit API used by pnpm 10.

### Changed

- Upgrade the pinned package manager to pnpm 11.13.0, which uses npm's supported bulk-advisory API.

## [0.1.0] - 2026-07-14

### Added

- Local-first macOS portfolio application built with Tauri, Rust, React, and TypeScript.
- Account-aware Trading 212 and Interactive Brokers CSV imports.
- Region-aware Robinhood UK and US account tracking pending validated import fixtures.
- Deterministic holdings, cost basis, valuation, allocation, income, reconciliation, and true total-return attribution.
- Configurable reporting currency, encrypted backups, and human-readable exports.
- Optional device-aware local AI setup grounded in deterministic analytics.
- Signed and notarised macOS release automation.
- Idempotent crates.io publication for the Rust crate during tagged releases.
- Open-source community health files, privacy-aware contribution templates, pull-request CI, Dependabot, and immutable GitHub Action pins.
- Keep a Changelog validation and tag-driven GitHub Release creation using human-curated release notes.
- Node 24-compatible Checkout v7 and Dependency Review v5 workflow actions.
- Signed in-app updates with an automatic availability check, visible download progress, verified installation, and app restart.

### Changed

- Reworked onboarding, imports, portfolio reports, settings, and private AI guidance to use clear, task-focused language instead of internal technical terms.
- Use latest IBKR position snapshots for current quantities, repair repeated imports without duplicating events, link symbol-only IBKR trades, and distinguish incomplete history from current-position errors.
- Apply exact Trading 212 stock-split rows, refresh official ECB reference exchange rates automatically, count missing currency pairs accurately, and show explicitly partial portfolio values without permitting incomplete snapshots.

### Security

- Bounded, atomic broker imports with duplicate detection and immutable source events.
- Loopback-only local AI access, restrictive content security policy, and owner-only local storage.
- Update archives signed by a dedicated key and verified against a public key embedded in the application.

[Unreleased]: https://github.com/kabudu/worth-weave/compare/v0.3.17...HEAD
[0.3.17]: https://github.com/kabudu/worth-weave/compare/v0.3.16...v0.3.17
[0.3.16]: https://github.com/kabudu/worth-weave/compare/v0.3.15...v0.3.16
[0.3.15]: https://github.com/kabudu/worth-weave/compare/v0.3.14...v0.3.15
[0.3.14]: https://github.com/kabudu/worth-weave/compare/v0.3.13...v0.3.14
[0.3.13]: https://github.com/kabudu/worth-weave/compare/v0.3.12...v0.3.13
[0.3.12]: https://github.com/kabudu/worth-weave/compare/v0.3.11...v0.3.12
[0.3.11]: https://github.com/kabudu/worth-weave/compare/v0.3.9...v0.3.11
[0.3.10]: https://github.com/kabudu/worth-weave/compare/v0.3.9...v0.3.10
[0.3.9]: https://github.com/kabudu/worth-weave/compare/v0.3.8...v0.3.9
[0.3.8]: https://github.com/kabudu/worth-weave/compare/v0.3.7...v0.3.8
[0.3.7]: https://github.com/kabudu/worth-weave/compare/v0.3.6...v0.3.7
[0.3.6]: https://github.com/kabudu/worth-weave/compare/v0.3.5...v0.3.6
[0.3.5]: https://github.com/kabudu/worth-weave/compare/v0.3.4...v0.3.5
[0.3.4]: https://github.com/kabudu/worth-weave/compare/v0.3.3...v0.3.4
[0.3.3]: https://github.com/kabudu/worth-weave/compare/v0.3.2...v0.3.3
[0.3.2]: https://github.com/kabudu/worth-weave/compare/v0.3.1...v0.3.2
[0.3.1]: https://github.com/kabudu/worth-weave/compare/v0.3.0...v0.3.1
[0.3.0]: https://github.com/kabudu/worth-weave/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/kabudu/worth-weave/compare/v0.1.1...v0.2.0
[0.1.1]: https://github.com/kabudu/worth-weave/compare/v0.1.0...v0.1.1
[0.1.0]: https://github.com/kabudu/worth-weave/releases/tag/v0.1.0
