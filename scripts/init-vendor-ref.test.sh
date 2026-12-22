#!/usr/bin/env bash
#
# Offline tests for scripts/init-vendor-ref.sh.
#
# They build a throwaway git repository, push it to a throwaway bare repository,
# and point EDUKE32_URL at that bare repository with a file:// URL. Nothing here
# touches the network, the real vendor-ref/ checkout, or any game asset.
#
# Run: bash scripts/init-vendor-ref.test.sh

set -euo pipefail

here=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
sut="$here/init-vendor-ref.sh"
tmp=$(mktemp -d "${TMPDIR:-/tmp}/init-vendor-ref.test.XXXXXX") || {
  printf 'could not create a scratch directory\n' >&2
  exit 1
}
trap 'rm -rf -- "$tmp"' EXIT

fail() { printf 'FAIL: %s\n' "$*" >&2; exit 1; }
check_eq() { [ "$1" = "$2" ] || fail "$3 (expected '$2', got '$1')"; }
head_of() { git -C "$1" rev-parse HEAD; }

# run_sut <destination> [script flags...]
run_sut() {
  local dest=$1
  shift
  EDUKE32_URL="$origin" EDUKE32_COMMIT="$pin" VENDOR_DIR="$dest" \
    bash "$sut" "$@"
}

# A three-commit upstream. The pin is deliberately not the branch tip: that is
# what the real pin may look like, and it forces the script to fetch a commit
# that is not advertised as a ref. `older` exists so a checkout can be moved off
# the pin.
origin="file://$tmp/origin.git"
git init --quiet --bare "$tmp/origin.git"
git init --quiet "$tmp/work"
git -C "$tmp/work" config user.name "init-vendor-ref test"
git -C "$tmp/work" config user.email "test@example.invalid"
printf 'one\n' >"$tmp/work/file.txt"
git -C "$tmp/work" add file.txt
git -C "$tmp/work" commit --quiet -m one
older=$(git -C "$tmp/work" rev-parse HEAD)
printf 'two\n' >>"$tmp/work/file.txt"
printf 'from pin\n' >"$tmp/work/new.txt"
git -C "$tmp/work" add new.txt
git -C "$tmp/work" commit --quiet -m two
pin=$(git -C "$tmp/work" rev-parse HEAD)
printf 'three\n' >>"$tmp/work/file.txt"
git -C "$tmp/work" commit --quiet -am three
git -C "$tmp/work" remote add origin "$origin"
git -C "$tmp/work" push --quiet origin HEAD:refs/heads/master
git -C "$tmp/origin.git" symbolic-ref HEAD refs/heads/master

# 1. A fresh clone lands exactly on the pin. When the local git/transport can
#    serve a by-SHA shallow fetch, the script takes that fast path; if not, it
#    falls back to a full fetch. Either way the pin is checked out.
dest_fast="$tmp/dest-fast"
run_sut "$dest_fast" >/dev/null
check_eq "$(head_of "$dest_fast")" "$pin" "fresh clone lands on the pin"
case "$(git -C "$dest_fast" rev-parse --is-shallow-repository)" in
  true) ;;
  false) printf 'note: this git served a full clone instead of a by-SHA fetch\n' ;;
  *) fail "unexpected shallow-repository answer" ;;
esac

# 2. A server that refuses the by-SHA fetch: simulate it with a git shim that
#    rejects the shallow fetch call and delegates everything else. The script
#    must fall back to a full fetch and still land on the pin.
shim="$tmp/shim"
mkdir -p "$shim"
real_git=$(command -v git)
cat >"$shim/git" <<SHIM
#!/usr/bin/env bash
for arg in "\$@"; do
  if [ "\$arg" = "--depth=1" ]; then
    printf 'shim: refusing a shallow fetch of one commit\n' >&2
    exit 1
  fi
done
exec "$real_git" "\$@"
SHIM
chmod +x "$shim/git"
dest_full="$tmp/dest-full"
EDUKE32_URL="$origin" EDUKE32_COMMIT="$pin" VENDOR_DIR="$dest_full" \
  PATH="$shim:$PATH" bash "$sut" >/dev/null
check_eq "$(head_of "$dest_full")" "$pin" "full-fetch fallback lands on the pin"
check_eq "$(git -C "$dest_full" rev-parse --is-shallow-repository)" "false" \
  "the fallback is a full checkout"

# 3. Re-running at the pin is a no-op and keeps untracked files (a local build).
touch "$dest_full/local-build-artifact"
if ! run_sut "$dest_full" | grep -q 'already at the pinned commit'; then
  fail "second run should report that it is already at the pin"
fi
check_eq "$(head_of "$dest_full")" "$pin" "second run leaves HEAD at the pin"
if [ ! -f "$dest_full/local-build-artifact" ]; then
  fail "second run must not delete an untracked file"
fi

# 4. A clean checkout at another commit is moved to the pin.
git -C "$dest_full" checkout --quiet --detach "$older"
run_sut "$dest_full" >/dev/null
check_eq "$(head_of "$dest_full")" "$pin" "a clean checkout is moved to the pin"
if [ ! -f "$dest_full/local-build-artifact" ]; then
  fail "moving commits must not delete an untracked file"
fi

# 5. A modified tracked file blocks the switch, and the edit survives.
git -C "$dest_full" checkout --quiet --detach "$older"
printf 'local edit\n' >>"$dest_full/file.txt"
if run_sut "$dest_full" >/dev/null 2>&1; then
  fail "a dirty work tree must be refused without --force"
fi
check_eq "$(head_of "$dest_full")" "$older" "a refused run leaves HEAD alone"
if ! grep -q 'local edit' "$dest_full/file.txt"; then
  fail "a refused run must keep the local edit"
fi

# 5b. An untracked file that the pin's tree would overwrite also blocks the
#     switch (git refuses it), and the file is kept.
printf 'untracked local file\n' >"$dest_full/new.txt"
if run_sut "$dest_full" >/dev/null 2>&1; then
  fail "an untracked file in the way must be refused without --force"
fi
check_eq "$(head_of "$dest_full")" "$older" "the untracked-file refusal leaves HEAD alone"
check_eq "$(cat "$dest_full/new.txt")" "untracked local file" \
  "a refused run must keep the untracked file"

# 6. --force discards the tracked edit, replaces the conflicting untracked file,
#    and lands on the pin.
run_sut "$dest_full" --force >/dev/null
check_eq "$(head_of "$dest_full")" "$pin" "--force lands on the pin"
if grep -q 'local edit' "$dest_full/file.txt"; then
  fail "--force should discard tracked modifications"
fi
check_eq "$(cat "$dest_full/new.txt")" "from pin" \
  "--force should replace the conflicting untracked file"

# 7. A directory that is not a git checkout is never deleted implicitly.
dest_plain="$tmp/not-a-repo"
mkdir -p "$dest_plain"
printf 'precious\n' >"$dest_plain/precious.txt"
if run_sut "$dest_plain" >/dev/null 2>&1; then
  fail "a non-checkout destination must be refused without --force"
fi
if [ ! -f "$dest_plain/precious.txt" ]; then
  fail "a refused run must not delete anything"
fi

# 8. --force may replace it, which is the documented explicit-opt-in case.
run_sut "$dest_plain" --force >/dev/null
check_eq "$(head_of "$dest_plain")" "$pin" "--force replaces a non-checkout destination"
if [ -e "$dest_plain/precious.txt" ]; then
  fail "--force should have replaced the non-checkout directory"
fi

# 9. An unavailable pin fails cleanly and leaves no half-made checkout.
dest_bad="$tmp/dest-bad"
if EDUKE32_URL="$origin" \
   EDUKE32_COMMIT="0000000000000000000000000000000000000000" \
   VENDOR_DIR="$dest_bad" bash "$sut" >/dev/null 2>&1; then
  fail "an unavailable commit must fail"
fi
if [ -e "$dest_bad" ]; then
  fail "a failed clone should be cleaned up"
fi

# 10. A destination that is the repo root is refused even with --force, so a
#     typo cannot turn the script into a destructive checkout of this repo.
if VENDOR_DIR="." bash "$sut" --force >/dev/null 2>&1; then
  fail "the repo root must never be used as the vendor destination"
fi

printf 'ok: init-vendor-ref.sh scenarios passed\n'
