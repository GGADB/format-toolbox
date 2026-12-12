"""Worker entry point. All job parameters arrive on a private pipe, never via argv."""
import json
from pathlib import Path
import sys


def main():
    job = json.load(sys.stdin)
    kind = job['id']
    if kind.startswith('d_'):
        from documents import run
    elif kind.startswith('r_'):
        from discs import run
    else:
        from utilities import run
    run(kind, [Path(p) for p in job['inputs']], Path(job['out']), job['cfg'], Path.cwd())


if __name__ == '__main__':
    try:
        main()
    except Exception as exc:
        print(str(exc) or type(exc).__name__, file=sys.stderr, flush=True)
        sys.exit(1)
