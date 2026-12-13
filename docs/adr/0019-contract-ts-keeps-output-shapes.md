# Generated TypeScript keeps output shapes

Status: Accepted

## Decision

The TypeScript the contract exports describes what the Daemon sends, not what it accepts. Export drops serde defaults and catch-all variants from each type before rendering, so a defaulted field stays required and a catch-all variant stays out of the union.

## Considered

- Keeping the serde attributes so optional fields render as optional: not adopted. The pinned `specta-serde` format has no switch that keeps explicit optionality while dropping the default.

## Why

A serde default or catch-all variant widens what the Daemon accepts on input. The App reads output, so rendering the wider shape would make it handle values the Daemon never sends.

## Notes

Lives in `crates/contracts/src/export.rs`. The code carries no pointer to this record.
