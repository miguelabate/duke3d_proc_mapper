#!/usr/bin/env bash
#
# init-vendor-ref.sh - put the pinned EDuke32 reference tree in vendor-ref/.
#
# Why this exists
#   Every engine rule recorded in docs/verify.md was read from EDuke32's source
#   (map format, z scale, cstat bits, names.h tiles, ...). vendor-ref/ is where
#   that source lives locally. It is git-ignored on purpose: it is a large
#   third-party checkout used read-only for reference, it is not part of the
#   Rust build, and it must never be committed (AGENTS.md). Nothing under
#   vendor-ref/ belongs in git, not even a .gitmodules entry.
#
# What it does
#   Makes <repo>/vendor-ref/eduke32 a git checkout of the pinned commit below.
#   - Already at the pin: print that and exit without touching anything, so a
#     local build (untracked files) or a local experiment survives a re-run.
#   - At another commit, clean tree: fetch the pin and check it out detached.
#   - At another commit, modified tracked files: refuse unless --force, because
#     switching commits would throw that work away. Untracked files are left
#     alone: git itself refuses a checkout that would overwrite one.
#   - Not a git checkout at all: refuse and delete nothing unless --force;
#     with --force the path is removed, which is stated before it happens.
#
# Usage
#   scripts/init-vendor-ref.sh [--force]
#
# Environment overrides (mainly so tests can point at scratch paths):
#   EDUKE32_URL     upstream clone URL
#   EDUKE32_COMMIT  full commit SHA to check out
#   VENDOR_DIR      destination (relative paths are resolved from the repo root)
#
# The URL and the SHA are the ones the checkout in the repo was taken from;
# they are also recorded in README.md and docs/verify.md. Do not change them
# without updating those files and re-checking the constants in docs/verify.md.

set -euo pipefail

EDUKE32_URL="${EDUKE32_URL:-https://voidpoint.io/terminx/eduke32.git}"
EDUKE32_COMMIT="${EDUKE32_COMMIT:-0baaeaab4d4169e6842a45002298b4458aff49a0}"
VENDOR_DIR="${VENDOR_DIR:-vendor-ref/eduke32}"

# Everything below is plain bash; the script only needs git.
say() { printf 'init-vendor-ref: %s\n' "$*"; }
die() { printf 'init-vendor-ref: error: %s\n' "$1" >&2; exit 1; }

usage() {
  cat <<'EOF'
Usage: scripts/init-vendor-ref.sh [--force]

Clones/updates the pinned EDuke32 checkout in vendor-ref/eduke32.

  --force   discard local modifications to tracked files, overwrite conflicting
            untracked files, and replace a destination that is not a git
            checkout (that directory is deleted). Refused otherwise.
  -h, --help  show this help
EOF
}

FORCE=0
while [ "$#" -gt 0 ]; do
  case "$1" in
    --force) FORCE=1 ;;
    -h|--help) usage; exit 0 ;;
    *) printf 'init-vendor-ref: error: unknown argument: %s\n' "$1" >&2; usage >&2; exit 2 ;;
  esac
  shift
done

# Find the repository root from this script's location, so the command works
# from any working directory.
SCRIPT_DIR=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
REPO_ROOT=$(git -C "$SCRIPT_DIR" rev-parse --show-toplevel 2>/dev/null) ||
  die "this script must live inside the repository (could not find its git root)"

# Drop empty and "." components and fold "..", so a destination written as "."
# or "vendor-ref/../vendor-ref" cannot slip past the safety checks below.
normalize_path() {
  local rest=$1 part out=''
  local -a parts=()
  # Walk one component at a time (no word splitting or globbing, so a path with
  # spaces or "*" is safe). Inputs are absolute; the result is absolute too.
  while [ -n "$rest" ]; do
    part=${rest%%/*}
    case "$rest" in
      */*) rest=${rest#*/} ;;
      *) rest='' ;;
    esac
    case "$part" in
      ''|.) ;;
      ..) if [ "${#parts[@]}" -gt 0 ]; then unset 'parts[${#parts[@]}-1]'; fi ;;
      *) parts+=("$part") ;;
    esac
  done
  for part in ${parts[@]+"${parts[@]}"}; do
    out="$out/$part"
  done
  printf '%s\n' "${out:-/}"
}

REPO_ROOT=$(normalize_path "$REPO_ROOT")
REPO_ROOT_REAL=$(cd -- "$REPO_ROOT" && pwd -P)

# Relative VENDOR_DIR is relative to the repo root, not to the caller's cwd.
case "$VENDOR_DIR" in
  /*) TARGET="$VENDOR_DIR" ;;
  *) TARGET="$REPO_ROOT/$VENDOR_DIR" ;;
esac
TARGET=$(normalize_path "$TARGET")

# Resolve an existing destination through symlinks so the checks below see what
# --force would really touch. A path that does not exist yet has nothing to
# resolve; its lexical form already went through normalize_path.
TARGET_REAL="$TARGET"
if [ -d "$TARGET" ]; then
  TARGET_REAL=$(cd -- "$TARGET" && pwd -P)
fi

# A guard against a VENDOR_DIR typo turning --force into "delete the repo":
# the destination must not be the repo root or one of its ancestors. Both the
# lexical and the symlink-resolved forms are checked.
refuse_if_dangerous() {
  local path=$1
  [ "$path" != "/" ] || die "refusing to use / as the destination"
  [ "$path" != "$REPO_ROOT" ] || die "refusing to use $path: it is the repository root"
  [ "$path" != "$REPO_ROOT_REAL" ] || die "refusing to use $path: it is the repository root"
  case "$REPO_ROOT/" in
    "$path"/*) die "refusing to use $path: it contains the repository at $REPO_ROOT" ;;
  esac
  case "$REPO_ROOT_REAL/" in
    "$path"/*) die "refusing to use $path: it contains the repository at $REPO_ROOT_REAL" ;;
  esac
}
refuse_if_dangerous "$TARGET"
if [ "$TARGET_REAL" != "$TARGET" ]; then
  refuse_if_dangerous "$TARGET_REAL"
fi

# True only when $1 is itself the top level of a git checkout. Comparing the
# resolved top level matters because `git -C` happily walks up to a parent
# repo, which would make a plain subdirectory look like a checkout.
is_git_checkout() {
  local dir=$1 top
  [ -d "$dir" ] || return 1
  top=$(git -C "$dir" rev-parse --show-toplevel 2>/dev/null) || return 1
  [ "$(cd -- "$dir" && pwd -P)" = "$(cd -- "$top" && pwd -P)" ]
}

has_commit() { git -C "$1" cat-file -e "${EDUKE32_COMMIT}^{commit}" 2>/dev/null; }

# Get the pinned commit into $1's object database. A shallow fetch of one
# commit is small and fast, but servers may refuse a request for an unadvertised
# object; in that case fall back to a regular fetch. The commit is verified by
# the caller before anything is checked out.
fetch_pin() {
  local repo=$1
  if has_commit "$repo"; then
    say "commit is already present locally"
    return 0
  fi
  say "fetching $EDUKE32_COMMIT from $EDUKE32_URL"
  if git -C "$repo" fetch --depth=1 origin "$EDUKE32_COMMIT"; then
    return 0
  fi
  say "server refused a fetch by commit id; fetching the full history instead"
  git -C "$repo" fetch origin
}

# If the destination is inside this repo but not ignored, git status would show
# the checkout. Warn rather than fail: tests point VENDOR_DIR at scratch paths
# outside the repo.
if git -C "$REPO_ROOT" check-ignore --quiet -- "$TARGET" 2>/dev/null; then
  :
elif [ "${TARGET#"$REPO_ROOT"/}" != "$TARGET" ]; then
  say "warning: $TARGET is inside the repo but is not git-ignored; do not commit it"
fi

# A non-checkout at the destination might be someone's work. Delete it only when
# asked explicitly, and say exactly what is about to be removed.
if { [ -e "$TARGET" ] || [ -L "$TARGET" ]; } && ! is_git_checkout "$TARGET"; then
  [ "$FORCE" -eq 1 ] ||
    die "$TARGET exists but is not a git checkout; refusing to delete it (re-run with --force to replace it)"
  say "--force: removing $TARGET, which is not a git checkout; its contents are lost"
  rm -rf -- "$TARGET"
fi

if is_git_checkout "$TARGET"; then
  head=$(git -C "$TARGET" rev-parse HEAD 2>/dev/null || true)
  if [ "$head" = "$EDUKE32_COMMIT" ]; then
    # Idempotent path: the pin is checked out. Untracked files (a build, a log,
    # a local experiment) stay exactly as they are.
    say "already at the pinned commit $EDUKE32_COMMIT; nothing to do"
    exit 0
  fi

  say "$TARGET is not at the pin (HEAD: ${head:-unknown})"

  # Only modifications to tracked files count as work that a checkout would
  # discard. Untracked files are not "dirty" in that sense, and git will abort a
  # checkout that would overwrite one, which is caught below.
  dirty=$(git -C "$TARGET" status --porcelain --untracked-files=no)
  if [ -n "$dirty" ]; then
    if [ "$FORCE" -eq 0 ]; then
      printf '%s\n' "$dirty" >&2
      die "$TARGET has local changes to tracked files; commit, stash or discard them, or re-run with --force"
    fi
    say "--force: local changes to tracked files will be discarded"
  fi

  if ! fetch_pin "$TARGET"; then
    die "could not fetch $EDUKE32_COMMIT from $EDUKE32_URL"
  fi
  has_commit "$TARGET" || die "commit $EDUKE32_COMMIT is not available from $EDUKE32_URL"

  checkout_args=(--detach)
  if [ "$FORCE" -eq 1 ]; then
    checkout_args+=(--force)
  fi
  if ! git -C "$TARGET" checkout "${checkout_args[@]}" "$EDUKE32_COMMIT"; then
    die "git could not switch $TARGET to $EDUKE32_COMMIT without overwriting local files; move them away or re-run with --force"
  fi
else
  # Fresh destination. git init + fetch (instead of clone) keeps the same fetch
  # logic for both paths. If anything fails, remove the half-made checkout so a
  # later run starts clean instead of refusing on a broken "not a checkout".
  say "cloning $EDUKE32_URL into $TARGET"
  git init --quiet "$TARGET"
  if ! git -C "$TARGET" remote add origin "$EDUKE32_URL" ||
     ! fetch_pin "$TARGET" ||
     ! has_commit "$TARGET" ||
     ! git -C "$TARGET" checkout --detach "$EDUKE32_COMMIT"; then
    rm -rf -- "$TARGET"
    die "could not clone $EDUKE32_URL at $EDUKE32_COMMIT; removed the partial checkout at $TARGET"
  fi
fi

head=$(git -C "$TARGET" rev-parse HEAD)
[ "$head" = "$EDUKE32_COMMIT" ] ||
  die "checkout ended at $head, expected $EDUKE32_COMMIT"
say "ready: $TARGET at $EDUKE32_COMMIT"
