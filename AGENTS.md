## Agent skills

### Issue tracker

GitHub issues (`zardonc/Vane-Snip`) via the `gh` CLI. See `docs/agents/issue-tracker.md`.

### Triage labels

Default five canonical labels (`needs-triage`, `needs-info`, `ready-for-agent`, `ready-for-human`, `wontfix`). See `docs/agents/triage-labels.md`.

### Domain docs

Single-context (`GLOSSARY.md` and `docs/adr/` at the repo root). See `docs/agents/domain.md`.

## Development workflow

Before invoking development dependencies or collecting large tool outputs, consult [LOCAL-DEV-ENV.md](LOCAL-DEV-ENV.md) when present and follow its requirements. In a linked worktree without it, use `git worktree list --porcelain` to locate the primary checkout and read its copy when present.

## UI development principles

Follow the [UI control labeling principle in DESIGN.md](DESIGN.md#ui-control-labeling) when adding or changing application interfaces. Prefer icon-only buttons and options when users can understand their meaning; avoid additional visible text and retain hover tooltips. Keep visible labels when an icon alone would be ambiguous.
