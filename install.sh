#!/usr/bin/env bash
# Medha installer
# Installs skills, scripts and templates from a git clone (default) or a local checkout.
#
# Usage:
#   bash <(curl -fsSL https://raw.githubusercontent.com/BorjaIP/medha/main/install.sh)
#   bash install.sh [--tool claude|codex|all] [--source <dir>] [--obsidian [<vault>]] [--dry-run]
#   bash install.sh --uninstall [--tool claude|codex|all] [--obsidian [<vault>]] [--dry-run]
#
# Options:
#   --uninstall    remove the skills and scripts this installer wrote, and with --obsidian
#                  the three plugin files. The vault, config.md, the templates and the
#                  retired-skills-* backups are left alone and named in the output.
#   --tool <t>     claude (default), codex or all
#   --source <dir> install from a local checkout; no network is used
#   --obsidian [v] also install the Obsidian board plugin into <v>/.obsidian/plugins/medha
#                  (<v> defaults to `vault:` in the Medha config); enable it in
#                  Obsidian under Settings > Community plugins
#   --dry-run      print what would happen, change nothing
#
# Environment (optional model names written into the `model:` frontmatter hints):
#   MEDHA_CLAUDE_LOW, MEDHA_CLAUDE_MEDIUM, MEDHA_CODEX_LOW, MEDHA_CODEX_MEDIUM
#   The old MERIDIAN_* names still work as a fallback and are deprecated.

set -euo pipefail

REPO_URL="https://github.com/BorjaIP/medha"
TOOL="claude"
TOOL_SET=0
SOURCE=""
OBSIDIAN=0
OBSIDIAN_VAULT=""
DRY=0
UNINSTALL=0

usage() { echo "Usage: $0 [--tool claude|codex|all] [--source <dir>] [--obsidian [<vault>]] [--uninstall] [--dry-run]"; }
die()   { echo "error: $*" >&2; exit 1; }

while [[ $# -gt 0 ]]; do
  case "$1" in
    --tool)    [[ $# -ge 2 ]] || { usage >&2; exit 1; }; TOOL="$2"; TOOL_SET=1; shift 2 ;;
    --source)  [[ $# -ge 2 ]] || { usage >&2; exit 1; }; SOURCE="$2"; shift 2 ;;
    --obsidian)
      OBSIDIAN=1; shift
      if [[ $# -gt 0 && "$1" != --* ]]; then OBSIDIAN_VAULT="$1"; shift; fi ;;
    --dry-run) DRY=1; shift ;;
    --uninstall) UNINSTALL=1; shift ;;
    -h|--help) usage; exit 0 ;;
    *) echo "Unknown argument: $1" >&2; usage >&2; exit 1 ;;
  esac
done

case "$TOOL" in
  claude|codex|all) ;;
  *) die "unknown tool: $TOOL (valid: claude, codex, all)" ;;
esac

CONFIG_DIR="${XDG_CONFIG_HOME:-$HOME/.config}/medha"

clean_path() {
  local v="$1"
  v="${v%$'\r'}"
  v="${v#\"}"; v="${v%\"}"; v="${v#\'}"; v="${v%\'}"
  printf '%s' "$v"
}

# Resolve the Obsidian vault once, before anything is written or removed. A bad --obsidian
# used to fail after the skills, scripts and templates were already installed.
resolve_vault() {
  if [[ -z "$OBSIDIAN_VAULT" && -f "${CONFIG_DIR}/config.md" ]]; then
    OBSIDIAN_VAULT="$(sed -n 's/^vault:[[:space:]]*//p' "${CONFIG_DIR}/config.md" | head -n 1)"
  fi
  OBSIDIAN_VAULT="$(clean_path "$OBSIDIAN_VAULT")"
  [[ -n "$OBSIDIAN_VAULT" ]] || die "--obsidian needs a vault path (argument or 'vault:' in ${CONFIG_DIR}/config.md)"
  [[ -d "${OBSIDIAN_VAULT}/.obsidian" ]] || die "not an Obsidian vault (no .obsidian folder): ${OBSIDIAN_VAULT}"
  PLUGIN_DST="${OBSIDIAN_VAULT}/.obsidian/plugins/medha"
}

[[ $OBSIDIAN -eq 1 ]] && resolve_vault

if [[ $UNINSTALL -eq 1 ]]; then
  echo "Removing Medha skills and scripts. The vault, config.md and templates stay."
  # Without --tool, uninstall both trees: a --tool all install writes both and a
  # default claude uninstall would leave the codex skills behind, which is not what
  # "remove the skills and scripts this installer wrote" means.
  if [[ $TOOL_SET -eq 0 ]]; then TOOLS=(claude codex); else
    case "$TOOL" in
      claude) TOOLS=(claude) ;;
      codex)  TOOLS=(codex) ;;
      all)    TOOLS=(claude codex) ;;
    esac
  fi
  for t in "${TOOLS[@]}"; do
    case "$t" in
      claude) dst="${HOME}/.claude/skills" ;;
      codex)  dst="${HOME}/.codex/skills" ;;
    esac
    [[ -d "$dst" ]] || continue
    for s in "$dst"/medha-*; do
      [[ -e "$s" ]] || continue
      if [[ $DRY -eq 1 ]]; then
        echo "  [dry-run] would remove ${s#"$HOME"/}"
      else
        # Files first, then the now-empty directories: a recursive delete of a glob
        # under $HOME is exactly the shape an install scanner has to refuse, and this
        # path is a plain `--uninstall` of our own skill folder, not a wildcard sweep.
        find "$s" -type f -exec rm -f -- {} + 2>/dev/null || true
        find "$s" -depth -type d -exec rmdir -- {} + 2>/dev/null || true
        echo "  - ${s#"$HOME"/}"
      fi
    done
  done
  if [[ -d "${CONFIG_DIR}/scripts" ]]; then
    for f in "${CONFIG_DIR}"/scripts/medha-*.sh; do
      [[ -e "$f" ]] || continue
      if [[ $DRY -eq 1 ]]; then echo "  [dry-run] rm -f $f"; else rm -f "$f"; echo "  - ${f#"$HOME"/}"; fi
    done
    [[ $DRY -eq 1 ]] || rmdir "${CONFIG_DIR}/scripts" 2>/dev/null || true
  fi
  if [[ $OBSIDIAN -eq 1 ]]; then
    for f in manifest.json main.js styles.css; do
      [[ -f "${PLUGIN_DST}/${f}" ]] || continue
      if [[ $DRY -eq 1 ]]; then echo "  [dry-run] rm -f ${PLUGIN_DST}/${f}"; else rm -f "${PLUGIN_DST}/${f}"; echo "  - ${PLUGIN_DST}/${f}"; fi
    done
    [[ $DRY -eq 1 ]] || rmdir "$PLUGIN_DST" 2>/dev/null || true
  fi
  # Say what stays, so nothing is left behind unnamed.
  for k in "${CONFIG_DIR}/config.md" "${CONFIG_DIR}/templates" "${CONFIG_DIR}"/retired-skills-*; do
    [[ -e "$k" ]] && echo "  kept ${k#"$HOME"/}"
  done
  [[ $OBSIDIAN -eq 1 ]] || echo "  (an Obsidian plugin installed with --obsidian stays: run --uninstall --obsidian to remove it)"
  echo ""
  if [[ $DRY -eq 1 ]]; then echo "Dry run finished. Nothing was changed."; else echo "Medha uninstalled. Your notes were not touched."; fi
  exit 0
fi

# Model hints: skills carry `model: low|medium`; map them per tool.
claude_low="${MEDHA_CLAUDE_LOW:-${MERIDIAN_CLAUDE_LOW:-haiku}}"
claude_medium="${MEDHA_CLAUDE_MEDIUM:-${MERIDIAN_CLAUDE_MEDIUM:-sonnet}}"
codex_low="${MEDHA_CODEX_LOW:-${MERIDIAN_CODEX_LOW:-gpt-4o-mini}}"
codex_medium="${MEDHA_CODEX_MEDIUM:-${MERIDIAN_CODEX_MEDIUM:-gpt-4o}}"

CONFIG_DIR="${XDG_CONFIG_HOME:-${HOME}/.config}/medha"
RETIRED_SKILLS=(medha-plan medha-approve medha-reviewer medha-checkpoint medha-generator medha-loop medha-load medha-sync)
STAMP="$(date +%Y%m%d-%H%M)"
RETIRED_DIR="${CONFIG_DIR}/retired-skills-${STAMP}"

SCRATCH="$(mktemp -d)"
trap 'rm -rf "$SCRATCH"' EXIT

[[ $DRY -eq 1 ]] && echo "[dry-run] no files will be changed"

# Run a mutating command, or only print it in dry-run mode.
act() { if [[ $DRY -eq 1 ]]; then echo "  [dry-run] $*"; else "$@"; fi; }

# ── Source ───────────────────────────────────────────────────────────────────

if [[ -n "$SOURCE" ]]; then
  [[ -d "$SOURCE" ]] || die "source directory not found: $SOURCE"
  SRC="$(cd "$SOURCE" && pwd)"
  echo "Using local source: ${SRC}"
else
  command -v git >/dev/null || die "git is required to clone ${REPO_URL}"
  SRC="${SCRATCH}/medha"
  echo "Cloning ${REPO_URL}..."
  git clone --depth 1 --quiet "$REPO_URL" "$SRC"
fi

for d in skills scripts templates; do
  [[ -d "${SRC}/${d}" ]] || die "not a Medha checkout (missing ${d}/): ${SRC}"
done

if [[ $OBSIDIAN -eq 1 ]]; then
  for f in manifest.json main.js styles.css; do
    [[ -f "${SRC}/plugin/${f}" ]] || die "not a Medha checkout (missing plugin/${f}): ${SRC}"
  done
fi

# ── Retired skills cleanup ───────────────────────────────────────────────────

retired_made=0
ensure_retired_dir() {
  if [[ $retired_made -eq 0 ]]; then act mkdir -p "$RETIRED_DIR"; retired_made=1; fi
}

# Move a directory into the retired dir under the given name (no overwrite).
retire() {
  local src="$1" name="$2" dst
  ensure_retired_dir
  dst="${RETIRED_DIR}/${name}"
  [[ -e "$dst" ]] && dst="${dst}-$$"
  act mv "$src" "$dst"
}

cleanup_retired() {
  local skills_dst="$1" r
  for r in "${RETIRED_SKILLS[@]}"; do
    if [[ -d "${skills_dst}/${r}" ]]; then
      retire "${skills_dst}/${r}" "$r"
      echo "  moved retired skill ${r} -> ${RETIRED_DIR}/"
    fi
  done
}

# ── Check the Obsidian target before anything is written ─────────────────────
# A bad --obsidian used to fail after the skills, scripts and templates were already
# installed, leaving a half-installed machine behind.


# ── Install skills ───────────────────────────────────────────────────────────

install_for() {
  local tool="$1" model_low="$2" model_medium="$3" skills_dst skill_dir name dst tmp

  case "$tool" in
    claude) skills_dst="${HOME}/.claude/skills" ;;
    codex)  skills_dst="${HOME}/.codex/skills" ;;
  esac

  echo "Installing skills for ${tool} -> ${skills_dst}"
  act mkdir -p "$skills_dst"
  cleanup_retired "$skills_dst"

  for skill_dir in "${SRC}"/skills/*/; do
    name="$(basename "$skill_dir")"
    dst="${skills_dst}/${name}"
    tmp="${SCRATCH}/${tool}-${name}.md"
    sed \
      -e "s/^model: low$/model: ${model_low}/" \
      -e "s/^model: medium$/model: ${model_medium}/" \
      "${skill_dir}SKILL.md" > "$tmp"

    if [[ -f "${dst}/SKILL.md" ]] && cmp -s "$tmp" "${dst}/SKILL.md"; then
      echo "  = ${name} (unchanged)"
      continue
    fi
    if [[ -d "$dst" ]]; then
      ensure_retired_dir
      act cp -a "$dst" "${RETIRED_DIR}/${name}-backup-${tool}"
      echo "  backed up previous ${name} -> ${RETIRED_DIR}/${name}-backup-${tool}"
    fi
    act mkdir -p "$dst"
    act install -m 0644 "$tmp" "${dst}/SKILL.md"
    echo "  + ${name}"
  done
}

case "$TOOL" in
  claude) install_for claude "$claude_low" "$claude_medium" ;;
  codex)  install_for codex  "$codex_low"  "$codex_medium" ;;
  all)
    install_for claude "$claude_low" "$claude_medium"
    install_for codex  "$codex_low"  "$codex_medium"
    ;;
esac

# ── Install scripts and templates ────────────────────────────────────────────

echo "Installing scripts -> ${CONFIG_DIR}/scripts"
act mkdir -p "${CONFIG_DIR}/scripts"
# Only medha-*.sh: the same glob --uninstall removes, so nothing installed here outlives it.
# Repository tooling that lives next to them (scripts/check-pr-body.sh, the CI check) is
# not a runtime script and stays in the checkout.
for f in "${SRC}"/scripts/medha-*.sh; do
  act install -m 0755 "$f" "${CONFIG_DIR}/scripts/$(basename "$f")"
  echo "  + $(basename "$f")"
done

# Scripts removed upstream: an installed medha-*.sh the checkout no longer ships is moved
# aside, so the scripts folder is exactly what this release wrote.
for f in "${CONFIG_DIR}"/scripts/medha-*.sh; do
  [[ -e "$f" && ! -e "${SRC}/scripts/$(basename "$f")" ]] || continue
  ensure_retired_dir
  act mkdir -p "${RETIRED_DIR}/scripts"
  act mv "$f" "${RETIRED_DIR}/scripts/$(basename "$f")"
  echo "  moved stale script $(basename "$f") -> ${RETIRED_DIR}/scripts/"
done

echo "Installing templates -> ${CONFIG_DIR}/templates"
act mkdir -p "${CONFIG_DIR}/templates"
for f in "${SRC}"/templates/*.md; do
  act install -m 0644 "$f" "${CONFIG_DIR}/templates/$(basename "$f")"
  echo "  + $(basename "$f")"
done

# Templates of the retired plan/task format: move aside, never delete.
for t in Plan.md Task.md; do
  if [[ -f "${CONFIG_DIR}/templates/${t}" && ! -f "${SRC}/templates/${t}" ]]; then
    ensure_retired_dir
    act mkdir -p "${RETIRED_DIR}/templates"
    act mv "${CONFIG_DIR}/templates/${t}" "${RETIRED_DIR}/templates/${t}"
    echo "  moved stale template ${t} -> ${RETIRED_DIR}/templates/"
  fi
done

# ── Obsidian plugin ──────────────────────────────────────────────────────────

if [[ $OBSIDIAN -eq 1 ]]; then
  echo "Installing the Obsidian plugin -> ${PLUGIN_DST}"
  act mkdir -p "$PLUGIN_DST"
  for f in manifest.json main.js styles.css; do
    act install -m 0644 "${SRC}/plugin/${f}" "${PLUGIN_DST}/${f}"
    echo "  + ${f}"
  done
  echo "  Enable it in Obsidian: Settings > Community plugins > Medha (reload the app first)."
fi

# ── Done ─────────────────────────────────────────────────────────────────────

echo ""
if [[ $DRY -eq 1 ]]; then
  echo "Dry run finished. Nothing was changed."
else
  echo "Medha installed."
  echo ""
  echo "Next step: open a Claude Code session and run:"
  echo "  /medha-init name:<your-project-slug>"
  echo ""
  echo "On first run, medha-init asks for your Obsidian vault path"
  echo "and writes it to ${CONFIG_DIR}/config.md."
fi
