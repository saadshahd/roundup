# The Changes corner sits in the first pane's head row

Status: Accepted

## Decision

The first pane's head draws the corner control in its own row (`InRow`), so each cell keeps its width and none covers a control of the row. Until a head holds it (no pane yet, or a pane still loading) the view draws it at its top-right (`InView`), where no row of its own stands.

## Considered

- Always draw it over the view's top-right: it covers a control of the pane's head row.

## Why

A head row holds controls up to its edge. Placing the corner in that row shares the width among cells; drawing it over the row hides a control.

## Notes

The view holds the fallback only while no head holds the corner.
