"""Whether a closed work Issue was retired: its scenarios left `main`."""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
import orders  # noqa: E402


def settled(issue, root):
    """True when `issue` (the REST object) was closed as not planned and its title and body name scenario ids, none of
    which any `root/scenarios/*.md` file names."""
    names = set(orders.scenario_ids(f"{issue['title']}\n{issue['body'] or ''}"))
    return issue.get('state_reason') == 'not_planned' and bool(names) and not any(
        names & set(orders.scenario_ids(path.read_text())) for path in (Path(root) / 'scenarios').glob('*.md'))
