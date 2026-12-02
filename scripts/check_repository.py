"""Check the public source boundary and local Markdown links; no network or keys."""
import re
import subprocess
from pathlib import Path
from urllib.parse import unquote

ROOT = Path(__file__).resolve().parents[1]


def tracked_files():
    result = subprocess.run(['git', 'ls-files', '-z'], cwd=ROOT, capture_output=True, check=True)
    return [ROOT / name for name in result.stdout.decode('utf-8').split('\0') if name]


def main():
    files = tracked_files()
    errors = []
    for path in files:
        relative = path.relative_to(ROOT).as_posix()
        if ('.pulse' in path.parts or '.venv' in path.parts or '__pycache__' in path.parts
                or relative.startswith('archive/') or path.name == '.env'
                or (path.name.startswith('.env.') and not path.name.endswith('.example'))):
            errors.append(f'Private/local artifact tracked: {relative}')
        if path.suffix != '.md':
            continue
        text = path.read_text(encoding='utf-8')
        for target in re.findall(r'!?\[[^\]]*\]\(([^)]+)\)', text):
            target = target.split(' "')[0].strip('<>')
            if not target or target.startswith(('#', 'http:', 'https:', 'mailto:')):
                continue
            target = unquote(target.split('#')[0])
            if target and not (path.parent / target).exists():
                errors.append(f'Broken local link in {relative}: {target}')
    for asset in ['docs/assets/report-overview.png', 'docs/assets/pulse-mark.svg',
                  'examples/review-demo/session.json', 'examples/review-demo/team.png',
                  'examples/review-demo/pricing.png']:
        if not (ROOT / asset).is_file():
            errors.append(f'Missing demo/documentation asset: {asset}')
    if errors:
        raise SystemExit('\n'.join(errors))
    print(f'Publication boundary and local Markdown links passed ({len(files)} tracked files).')


if __name__ == '__main__':
    main()
