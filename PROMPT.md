# Kicking off the implementation loop (Claude Desktop → Code tab)

Open this folder (C:\code\Xenon) in the Code tab, then paste ONE of these.

## Boss's original
/loop 60s keep implementing the code mvp according to the specifications: C:\code\Xenon . keep this task in the background tasks.  build and test the library for reading and rendering the pptx and keynote files.

## Recommended (same loop, spec-aligned)
/loop 60s Read CLAUDE.md and docs/PROGRESS.md, then continue implementing the Xenon MVP per the specifications in this repo (Phase 0-1; .pptx only — Keynote is out of spec, flag it in docs/decisions/ instead of implementing). Work red-then-green with fixtures, keep cargo build and cargo test green, and end the iteration by updating docs/PROGRESS.md and committing with REQ ids in the message.

Notes
- /loop runs as a background task and each iteration gets a fresh context —
  CLAUDE.md + docs/PROGRESS.md are the continuity mechanism (already set up).
- Omit the interval (`/loop <prompt>`) and Claude self-paces; 60s is aggressive
  but works since iterations queue behind each other.
- Difference from the original prompt: "keynote" is excluded because the entire
  v1.9 suite specifies OPC/.pptx only (SPEC-03 returns E_NOT_OPC for anything
  else); implementing Keynote without a spec would violate the suite's own
  rules. The recommended prompt has the agent flag it for a decision instead.
