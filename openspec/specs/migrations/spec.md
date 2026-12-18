# migrations Specification

## Purpose
TBD - created by archiving change fix-migration-0009-checksum. Update Purpose after archive.

## Requirements

### Requirement: Migraciones publicadas son inmutables y la 0009 se restaura
The system MUST keep published migration `0009_api_tokens.sql` byte-identical to its original released content (checksum preserved). Any schema change to `api_tokens` MUST be delivered as a new migration.

#### Scenario: Existing deployment upgrades
- **WHEN** a database already applied original migration 0009 (3-scope CHECK)
- **THEN** the embedded migrator MUST accept migration 0009 without VersionMismatch and MUST apply migration 0012 to expand scopes to 7 values while preserving existing rows.
