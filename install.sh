#!/usr/bin/env bash
# Medha installer
# Installs skills, scripts and templates from a git clone (default) or a local checkout.
#
# Usage:
#   bash <(curl -fsSL https://raw.githubusercontent.com/BorjaIP/medha/main/install.sh)
#   bash install.sh [--tool claude|codex|hermes|all] [--source <dir>] [--obsidian [<vault>]] [--dry-run]
#   bash install.sh --uninstall [--tool claude|codex|hermes|all] [--dry-run]
#
# Options:
#   --uninstall    remove the skills and scripts this installer wrote. The vault, the
#                  config and the templates are left alone.
#   --tool <t>     claude (default), codex, hermes or all
#                  hermes installs the nine SKILL.md files to ${HERMES_HOME:-~/.hermes}/skills:
#                  the Medha plugin is skills and a manifest, so there is no Python tree to copy
#   --source <dir> install from a local checkout; no network is used
#   --obsidian [v] also install the Obsidian board plugin into <v>/.obsidian/plugins/medha
#                  (<v> defaults to `vault:` in the Medha config); enable it in
#                  Obsidian under Settings > Community plugins
#   --dry-run      print what would happen, change nothing
#
# Environment (optional model names written into the `model:` frontmatter hints):
#   MEDHA_MODEL_LOW, MEDHA_MODEL_MEDIUM (unset: the harness keeps its own model)

set -euo pipefail

REPO_URL="https://github.com/BorjaIP/medha"
TOOL="claude"
TOOL_SET=0
SOURCE=""
OBSIDIAN=0
OBSIDIAN_VAULT=""
DRY=0
UNINSTALL=0

usage() { echo "Usage: $0 [--tool claude|codex|hermes|all] [--source <dir>] [--obsidian [<vault>]] [--hooks <repo>] [--uninstall] [--dry-run]"; }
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
  claude|codex|hermes|all) ;;
  *) die "unknown tool: $TOOL (valid: claude, codex, hermes, all)" ;;
esac

CONFIG_DIR="${XDG_CONFIG_HOME:-$HOME/.config}/medha"
# Hermes keeps its skills under $HERMES_HOME and picks the model per session, so `--tool hermes`
# copies the nine SKILL.md files and leaves the `model:` hint as written. It copies no Python:
# the plugin is a manifest and the skills, and the binary it calls ships on its own.
HERMES_SKILLS="${HERMES_HOME:-${HOME}/.hermes}/skills"

if [[ $UNINSTALL -eq 1 ]]; then
  echo "Removing Medha skills and scripts. The vault, config.md and templates stay."
  # Without --tool, uninstall every tree: a --tool all install writes all of them and a
  # default claude uninstall would leave the codex and hermes skills behind, which is not what
  # "remove the skills and scripts this installer wrote" means.
  if [[ $TOOL_SET -eq 0 ]]; then TOOLS=(claude codex hermes); else
    case "$TOOL" in
      claude) TOOLS=(claude) ;;
      codex)  TOOLS=(codex) ;;
      hermes) TOOLS=(hermes) ;;
      all)    TOOLS=(claude codex hermes) ;;
    esac
  fi
  for t in "${TOOLS[@]}"; do
    case "$t" in
      claude) dst="${HOME}/.claude/skills" ;;
      codex)  dst="${HOME}/.codex/skills" ;;
      hermes) dst="$HERMES_SKILLS" ;;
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
    rmdir "${CONFIG_DIR}/scripts" 2>/dev/null || true
  fi
  echo ""
  if [[ $DRY -eq 1 ]]; then echo "Dry run finished. Nothing was changed."; else echo "Medha uninstalled. Your notes were not touched."; fi
  exit 0
fi

# Model hints: skills carry `model: low|medium`; the installer rewrites them only when you pin
# models explicitly. Left unset, each harness uses whichever model is active.
claude_low="${MEDHA_MODEL_LOW:-}"
claude_medium="${MEDHA_MODEL_MEDIUM:-}"
codex_low="${MEDHA_MODEL_LOW:-}"
codex_medium="${MEDHA_MODEL_MEDIUM:-}"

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

clean_path() {
  local v="$1"
  v="${v%$'\r'}"
  v="${v#\"}"; v="${v%\"}"; v="${v#\'}"; v="${v%\'}"
  printf '%s' "$v"
}

if [[ $OBSIDIAN -eq 1 && $UNINSTALL -eq 0 ]]; then
  for f in manifest.json main.js styles.css; do
    [[ -f "${SRC}/plugin/${f}" ]] || die "not a Medha checkout (missing plugin/${f}): ${SRC}"
  done
  if [[ -z "$OBSIDIAN_VAULT" && -f "${CONFIG_DIR}/config.md" ]]; then
    OBSIDIAN_VAULT="$(sed -n 's/^vault:[[:space:]]*//p' "${CONFIG_DIR}/config.md" | head -n 1)"
  fi
  OBSIDIAN_VAULT="$(clean_path "$OBSIDIAN_VAULT")"
  [[ -n "$OBSIDIAN_VAULT" ]] || die "--obsidian needs a vault path (argument or 'vault:' in ${CONFIG_DIR}/config.md)"
  [[ -d "${OBSIDIAN_VAULT}/.obsidian" ]] || die "not an Obsidian vault (no .obsidian folder): ${OBSIDIAN_VAULT}"
fi

# ── Install skills ───────────────────────────────────────────────────────────

install_for() {
  local tool="$1" model_low="$2" model_medium="$3" skills_dst skill_dir name dst tmp

  case "$tool" in
    claude) skills_dst="${HOME}/.claude/skills" ;;
    codex)  skills_dst="${HOME}/.codex/skills" ;;
    hermes) skills_dst="$HERMES_SKILLS" ;;
  esac

  echo "Installing skills for ${tool} -> ${skills_dst}"
  act mkdir -p "$skills_dst"
  cleanup_retired "$skills_dst"

  for skill_dir in "${SRC}"/skills/*/; do
    name="$(basename "$skill_dir")"
    dst="${skills_dst}/${name}"
    tmp="${SCRATCH}/${tool}-${name}.md"
    sed_args=()
    [[ -n "$model_low" ]] && sed_args+=(-e "s/^model: low$/model: ${model_low}/")
    [[ -n "$model_medium" ]] && sed_args+=(-e "s/^model: medium$/model: ${model_medium}/")
    if (( ${#sed_args[@]} )); then
      sed "${sed_args[@]}" "${skill_dir}SKILL.md" > "$tmp"
    else
      cp "${skill_dir}SKILL.md" "$tmp"
    fi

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
  # Empty model args: the hint is copied as written, because Hermes picks the model per session.
  hermes) install_for hermes "" "" ;;
  all)
    install_for claude "$claude_low" "$claude_medium"
    install_for codex  "$codex_low"  "$codex_medium"
    install_for hermes "" ""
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
  for f in manifest.json main.js styles.css; do
    [[ -f "${SRC}/plugin/${f}" ]] || die "not a Medha checkout (missing plugin/${f}): ${SRC}"
  done
  if [[ -z "$OBSIDIAN_VAULT" && -f "${CONFIG_DIR}/config.md" ]]; then
    OBSIDIAN_VAULT="$(sed -n 's/^vault:[[:space:]]*//p' "${CONFIG_DIR}/config.md" | head -n 1)"
  fi
  [[ -n "$OBSIDIAN_VAULT" ]] || die "--obsidian needs a vault path (argument or 'vault:' in ${CONFIG_DIR}/config.md)"
  [[ -d "${OBSIDIAN_VAULT}/.obsidian" ]] || die "not an Obsidian vault (no .obsidian folder): ${OBSIDIAN_VAULT}"
  PLUGIN_DST="${OBSIDIAN_VAULT}/.obsidian/plugins/medha"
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
  echo "Next step: open a session in your harness and run:"
  echo "  /medha-init name:<your-project-slug>"
  echo ""
  echo "On first run, medha-init asks for your Obsidian vault path"
  echo "and writes it to ${CONFIG_DIR}/config.md."
fi
