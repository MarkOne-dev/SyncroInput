---
trigger: always_on
---

# SyncroInput Workspace Standards

## Language Standard (English Only)

- All source code, technical artifacts, and programming deliverables MUST be written in **English** only. Never use Spanish (or any other language).
- This applies strictly to:
  - Identifiers (crates, modules, structs, enums, traits, functions, variables, parameters, constants, types)
  - Inline comments, block comments, and doc comments (`///`, `//!`)
  - Validation messages, error strings, log messages, and CLI/help output
  - Unit, integration, and E2E test names, mock data, assertions, and fixtures
  - Commit messages, branch names, and technical documentation inside the repository

## Git Workflow (Gitflow)

- Primary branches:
  - `main`: Production-ready releases only. Never commit directly to `main`.
  - `develop`: Integration branch for ongoing development. All feature work merges here.
- Supporting branches (branch off `develop` unless noted):
  - `feature/<short-description>`: New features or backend layers (merge into `develop`).
  - `fix/<short-description>`: Bug fixes on `develop` (merge into `develop`).
  - `release/<version>`: Release preparation branched from `develop` (merge into `main` and back into `develop`).
  - `hotfix/<short-description>`: Urgent production fixes branched from `main` (merge into `main` and `develop`).

## Commit Convention (Conventional Commits)

- Every commit message MUST follow Conventional Commits in English:
  `<type>(<optional-scope>): <short imperative summary>`
- Allowed types: `feat`, `fix`, `refactor`, `perf`, `test`, `docs`, `build`, `ci`, `chore`, `style`.
- Example: `feat(protocol): define binary frame header and message types`
- Use `!` after type/scope (or a `BREAKING CHANGE:` footer) for breaking changes.
