#!/usr/bin/env python3
"""Standalone documentation freshness validation and managed Git hook installation."""
import argparse
import json
import os
from pathlib import Path
import re
import shutil
import stat
import subprocess
import sys
import tempfile
from datetime import date

CONFIG_FILE = '.agent-config.json'
MARKER = '# Agent-Protocol managed pre-commit v2'


def document_name(name):
    if not isinstance(name, str) or not name.strip() or name != name.strip() or re.search(r'[\\\x00-\x1f\x7f:]', name) or name.startswith('/'):
        raise ValueError('Document path must be a nonempty project-relative path')
    if any(p in ('', '.', '..') or p.lower() == '.git' for p in name.split('/')) or name == CONFIG_FILE:
        raise ValueError(f'Unsafe document path: {name}')
    return name


def safe_path(root, name, config=False):
    if not config:
        document_name(name)
    root = Path(root).resolve()
    current = root
    for part in name.split('/'):
        current = current / part
        if current.is_symlink():
            raise ValueError(f'Symlink paths are not allowed: {name}')
    if not current.is_relative_to(root) or current == root:
        raise ValueError(f'Path escapes project: {name}')
    return current


def positive_integer(value):
    return type(value) in (int, float) and 0 < value <= 9007199254740991 and value == int(value)


def validate_config(value):
    if not isinstance(value, dict) or not isinstance(value.get('projectName'), str) or not value['projectName'].strip() or re.search(r'[\r\n]', value['projectName']):
        raise ValueError('Invalid config: projectName must be a nonempty single-line string')
    docs = value.get('documentation')
    if not isinstance(docs, dict):
        raise ValueError('Invalid config: documentation must be an object')
    document_name(docs.get('primary'))
    document_name(docs.get('secondary'))
    if not isinstance(docs.get('additional'), list):
        raise ValueError('Invalid config: additional must be an array')
    for name in docs['additional']:
        document_name(name)
    if not positive_integer(docs.get('enforceSection')):
        raise ValueError('Invalid config: enforceSection must be a positive integer')
    mapping = value.get('sectionMapping')
    if not isinstance(mapping, dict):
        raise ValueError('Invalid config: sectionMapping must be an object')
    for key, entry in mapping.items():
        if not key.strip() or not isinstance(entry, dict) or not isinstance(entry.get('sections'), list) or not all(positive_integer(n) for n in entry['sections']) or not isinstance(entry.get('description'), str):
            raise ValueError(f'Invalid config: sectionMapping entry {key}')
    return value


def load_config(project_root):
    return validate_config(json.loads(safe_path(project_root, CONFIG_FILE, True).read_text(encoding='utf-8')))


def parse_status(content, section_number):
    headings = []
    fence = None
    fence_size = 0
    for line in content.splitlines():
        marker = re.match(r'^ {0,3}(`{3,}|~{3,})(.*)$', line)
        if marker:
            if fence is None:
                fence, fence_size = marker[1][0], len(marker[1])
            elif marker[1][0] == fence and len(marker[1]) >= fence_size and not marker[2].strip():
                fence = None
        elif fence is None:
            m = re.match(r'^ {0,3}##[ \t]+[^0-9\n]*?([0-9]+)[.:][ \t]+Implementation[ \t]+Status(?:[ \t]|$)', line, re.I)
            if m and int(m[1]) == section_number:
                headings.append(line.strip())
    if len(headings) != 1:
        return False, None
    dates = re.findall(r'Last[ \t]+Updated:[ \t]*([0-9]{4}-[0-9]{2}-[0-9]{2})(?=[) \t]|$)', headings[0], re.I)
    if len(dates) != 1:
        return True, None
    try:
        date.fromisoformat(dates[0])
    except ValueError:
        return True, None
    return True, dates[0]


def content_status(content, number):
    has_section, updated = parse_status(content, number)
    return {'exists': True, 'has_section': has_section, 'last_updated': updated, 'is_today': updated == date.today().isoformat()}


def get_doc_status(filepath, section_number):
    result = {'exists': False, 'has_section': False, 'last_updated': None, 'is_today': False}
    try:
        path = Path(filepath)
        result['exists'] = path.exists()
        if path.is_symlink() or not path.is_file():
            return result
        return content_status(path.read_text(encoding='utf-8'), section_number)
    except (OSError, UnicodeError):
        return result


def git(root, *args):
    proc = subprocess.run(['git', '-C', str(root), *args], capture_output=True, text=True, encoding='utf-8')
    if proc.returncode:
        raise ValueError(proc.stderr.strip() or 'Git command failed')
    return proc.stdout.strip()


def indexed_content(root, name):
    # ls-files -z avoids quoting ambiguity; no option-like path arguments.
    records = git(root, 'ls-files', '--stage', '-z', '--', name).split('\0')
    matches = [r for r in records if r and r.split('\t', 1)[-1] == name]
    if len(matches) != 1:
        raise ValueError(f'Missing or unmerged staged file: {name}')
    meta = matches[0].split('\t', 1)[0].split()
    if meta[0] not in ('100644', '100755') or meta[2] != '0':
        raise ValueError(f'Staged file must be a regular file: {name}')
    proc = subprocess.run(['git', '-C', str(root), 'show', f':{name}'], capture_output=True)
    if proc.returncode:
        raise ValueError(f'Cannot read staged file: {name}')
    return proc.stdout.decode('utf-8')


def atomic_write(path, content, mode=0o644):
    path = Path(path)
    path.parent.mkdir(parents=True, exist_ok=True)
    if path.is_symlink() or (path.exists() and not path.is_file()):
        raise ValueError(f'Not a regular file: {path}')
    if path.exists():
        mode = stat.S_IMODE(path.stat().st_mode)
    fd, temporary = tempfile.mkstemp(prefix='.agent-protocol-', dir=path.parent)
    try:
        with os.fdopen(fd, 'w', encoding='utf-8') as stream:
            os.fchmod(stream.fileno(), mode)
            stream.write(content)
            stream.flush()
            os.fsync(stream.fileno())
        os.replace(temporary, path)
    finally:
        if os.path.exists(temporary):
            os.unlink(temporary)


MANAGED_HOOK = '''#!/bin/sh
# Agent-Protocol managed pre-commit v2
set -eu
PROJECT_ROOT="$(git rev-parse --show-toplevel)"
HOOK_DIR="$(dirname -- "$0")"
PREVIOUS="$HOOK_DIR/pre-commit.agent-protocol.previous"
if [ -x "$PREVIOUS" ]; then
    "$PREVIOUS" "$@"
fi
PYTHON_SCRIPT="$PROJECT_ROOT/scripts/verify-docs.py"
if [ ! -f "$PYTHON_SCRIPT" ] || [ -L "$PYTHON_SCRIPT" ]; then
    echo "Agent-Protocol: missing or unsafe validator: $PYTHON_SCRIPT" >&2
    exit 1
fi
if ! command -v python3 >/dev/null 2>&1; then
    echo "Agent-Protocol: python3 is required" >&2
    exit 1
fi
cd "$PROJECT_ROOT"
exec python3 "$PYTHON_SCRIPT" --staged
'''

LEGACY_HOOK = '#!/bin/sh\n# Agent-Protocol pre-commit hook\n\nPYTHON_SCRIPT="$(git rev-parse --show-toplevel)/scripts/verify-docs.py"\nif [ -f "$PYTHON_SCRIPT" ]; then\n    python3 "$PYTHON_SCRIPT"\n    if [ $? -ne 0 ]; then\n        echo "❌ COMMIT BLOCKED by Agent-Protocol: Documentation not updated"\n        echo "Run: python3 scripts/verify-docs.py"\n        exit 1\n    fi\nfi\n'


def install_hook(project_root):
    root = Path(project_root).resolve()
    if not root.is_dir():
        raise ValueError('Project directory does not exist')
    try:
        top = Path(git(root, 'rev-parse', '--show-toplevel')).resolve()
    except ValueError as error:
        if 'not a git repository' in str(error).lower():
            return {'status': 'skipped', 'message': 'No Git repository; enforcement not installed'}
        raise
    if top != root:
        raise ValueError('Project path must be the Git repository root')
    hook_path = Path(git(root, 'rev-parse', '--git-path', 'hooks/pre-commit'))
    if not hook_path.is_absolute():
        hook_path = root / hook_path
    # Reject symlink components instead of modifying an unexpected hook target.
    for p in [hook_path, *hook_path.parents]:
        if p.is_symlink():
            raise ValueError(f'Symlink hook path: {p}')
    hook_path.parent.mkdir(parents=True, exist_ok=True)
    previous = hook_path.with_name('pre-commit.agent-protocol.previous')
    existing = hook_path.read_bytes() if hook_path.exists() else b''
    legacy = existing.replace(b'# Generated by agent-protocol MCP server\n', b'') == LEGACY_HOOK.encode()
    destination = safe_path(root, 'scripts/verify-docs.py')
    if hook_path.exists() and existing != MANAGED_HOOK.encode() and not legacy:
        if previous.exists() or previous.is_symlink():
            raise ValueError(f'Cannot preserve hook: backup already exists at {previous}')
        if not hook_path.is_file():
            raise ValueError('Existing hook is not a regular file')
        shutil.copy2(hook_path, previous)
    if previous.is_symlink():
        raise ValueError('Previous hook must not be a symlink')
    destination.parent.mkdir(parents=True, exist_ok=True)
    atomic_write(destination, Path(__file__).read_text(encoding='utf-8'))

    atomic_write(hook_path, MANAGED_HOOK, 0o755)
    hook_path.chmod(0o755)
    return {'status': 'installed', 'message': str(hook_path), 'validator': 'scripts/verify-docs.py', 'previousHook': str(previous) if previous.exists() else None}


def validate_project(project_root, staged=False):
    root = Path(project_root).resolve()
    safe_path(root, CONFIG_FILE, True)
    config = validate_config(json.loads(indexed_content(root, CONFIG_FILE))) if staged else load_config(root)
    docs = config['documentation']
    names = list(dict.fromkeys([docs['primary'], docs['secondary'], *docs['additional']]))
    all_pass = True
    for name in names:
        path = safe_path(root, name)
        status = content_status(indexed_content(root, name), docs['enforceSection']) if staged else get_doc_status(path, docs['enforceSection'])
        passed = status['exists'] and status['has_section'] and status['is_today']
        all_pass = all_pass and passed
        print(f"{'PASS' if passed else 'FAIL'} {name}: section {docs['enforceSection']} {'found' if status['has_section'] else 'missing or ambiguous'}; last updated {status['last_updated'] or 'never'}; expected {date.today().isoformat()}")
    print('PASS: All documentation is compliant' if all_pass else 'FAIL: Documentation needs updating; update and stage the configured files')
    return 0 if all_pass else 1


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--staged', action='store_true', help='Validate Git index blobs instead of working-tree documents')
    parser.add_argument('--install-hook', metavar='PROJECT', help='Install or repair managed hook and copy this validator')
    args = parser.parse_args()
    try:
        if args.install_hook:
            print(json.dumps(install_hook(args.install_hook)))
            return 0
        return validate_project(os.getcwd(), args.staged)
    except (OSError, ValueError, TypeError, UnicodeError) as error:
        print(f'FAIL: {error}', file=sys.stderr)
        return 1


if __name__ == '__main__':
    sys.exit(main())
