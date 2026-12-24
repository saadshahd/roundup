import orders
import spec_only

SPECIFICATION = (
    '\nThis PR changes only `scenarios/`: it is a specification, whatever `Mode:` the work order names. Judge it by the Spec '
    'recipe. The code and tests the order needs come after the merge, so their absence is no defect. Reject it when it does '
    'not cover what the work order asks, contradicts another scenario, or cannot be built as written. Before the verdict, open '
    'the scenarios in `scenarios/` that cover the same call or state, not only the ones this diff changes.')


def said(pr):
    changed = [name for page in orders.gh('api', f'repos/{{owner}}/{{repo}}/pulls/{pr}/files?per_page=100', '--paginate', '--slurp')
               for file in page for name in (file['filename'], file.get('previous_filename')) if name]
    return [SPECIFICATION] if spec_only.only_scenarios(changed) else []
