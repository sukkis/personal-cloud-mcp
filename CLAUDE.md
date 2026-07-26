# personal-cloud-mcp — Project Instructions

Extends the global `CLAUDE.md` conventions (the `docs/` planning workflow,
the README/ARCHITECTURE/SECURITY split, TDD, git workflow). The following
are specific to how we work on this project.

## Step overviews and step size

- Every increment is broken into small implementation steps in its
  `docs/<name>.md` planning doc (see `docs/list_files.md` for the pattern).
  Each step must be small enough that a human reviewer can read the full
  diff and actually understand it — not just confirm tests pass.
- **At the start of each step**, before doing anything else (including
  before TDD Phase 1's failing test), give a short overview: which step
  this is, what it accomplishes, and how it fits into the increment's plan.
  This is a checkpoint for the reviewer to orient themselves before reading
  code, not a summary after the fact.
- Don't collapse multiple planned steps into a single diff to save time —
  reviewability is the point, not throughput. If a step turns out to be
  bigger than expected once underway, stop and propose splitting it rather
  than pushing through.
