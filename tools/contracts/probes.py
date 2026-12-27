"""C4's probe methods, in a checkout of their own, for the two tests that declare them and leave them undeclared."""
from contextlib import contextmanager
import os
from pathlib import Path
import shutil
import subprocess

ROOT = Path(__file__).resolve().parents[2]
# The three exposures a declaration can choose, each on a method of its own, so one build shows them all.
PROBES = {
    "contractProbe": ("contract_probe", 'all(schema(contracts::todo::TodoId, "A harmless contract fixture.")), measured("ping_p95_ms"), tool'),
    "contractProbeDoor": ("contract_probe_door", 'door(schema(contracts::todo::TodoId, "A harmless contract fixture.")), measured("ping_p95_ms"), tool'),
    "contractProbeNoTool": ("contract_probe_no_tool", 'none("Fixture has no tool"), off_path("Fixture outside workload"), text("A harmless contract fixture.")'),
}
DECLARATIONS = "".join(f'        "project.{method}": contracts::todo::TodoId => contracts::todo::TodoId, {handler}, {exposure};\n'
                       for method, (handler, exposure) in PROBES.items())
HANDLERS = "\nimpl Todos {" + "".join(f'''
    pub async fn {handler}(&self, ctx: &Ctx, p: contracts::todo::TodoId) -> Result<contracts::todo::TodoId, crate::error::Error> {{
        ctx.touch(contracts::Verb::Read, "c4:{method}")?;
        Ok(contracts::todo::TodoId {{id: p.id + 1}})
    }}
''' for method, (handler, _) in PROBES.items()) + "}\n"
POLICY_ROWS = "".join(f'    ("project.{method}", PLAIN),\n' for method in PROBES)
ANCHOR = '    ("project.get", PLAIN),\n'


def isolated(target):
    """A clean checkout of HEAD at one path, each file dated as in ROOT where the two are the same: an earlier build in `target`
    then serves every crate this commit left alone. The test writes each file it changes, so those are always built."""
    checkout = target / "checkout"
    shutil.rmtree(checkout, ignore_errors=True)
    subprocess.run(["git", "worktree", "prune"], cwd=ROOT, check=True)
    subprocess.run(["git", "worktree", "add", "--detach", str(checkout), "HEAD"], cwd=ROOT, check=True, capture_output=True)
    edited = subprocess.check_output(["git", "diff", "-z", "--name-only", "HEAD"], cwd=ROOT, text=True).split("\0")
    for name in set(subprocess.check_output(["git", "ls-files", "-z"], cwd=checkout, text=True).split("\0")) - set(edited) - {""}:
        if (ROOT / name).exists() and not (ROOT / name).is_symlink():
            shutil.copystat(ROOT / name, checkout / name)
    return checkout


@contextmanager
def probed(part):
    """A checkout whose handlers, policy and MCP tests know the three probe methods that no declaration names yet, and a
    function that runs a command in it. Each `part` keeps a build folder of its own, so the parts run side by side."""
    target = ROOT / f"target/c4-{part}"
    checkout = isolated(target)

    def run(*args, **env):
        result = subprocess.run(args, cwd=checkout, env={**os.environ, "CARGO_TARGET_DIR": str(target), **env}, text=True, capture_output=True)
        assert result.returncode == 0, f"{args} {env}\n{result.stdout}{result.stderr}"

    try:
        handler = checkout / "crates/todos/src/dispatch.rs"
        handler.write_text(handler.read_text() + HANDLERS)
        policy = checkout / "crates/rupd/src/route/policy.rs"
        table = policy.read_text()
        assert ANCHOR in table
        policy.write_text(table.replace(ANCHOR, POLICY_ROWS + ANCHOR, 1))
        integration = checkout / "crates/rup/tests/mcp.rs"
        integration.write_text(integration.read_text() + '\n#[allow(dead_code)]\n#[path = "../src/mcp/c4_adapter.rs"]\nmod c4_adapter;\n#[allow(dead_code)]\n#[path = "../src/machine.rs"]\nmod machine;\n#[allow(dead_code)]\n#[path = "../src/seq.rs"]\nmod seq;\n#[allow(dead_code)]\n#[path = "../src/pending.rs"]\nmod pending;\n')
        adapter = checkout / "crates/rup/src/mcp.rs"
        production = adapter.read_text().replace("#[cfg(test)]\nmod tests;", "")
        (adapter.parent / "mcp/c4_adapter.rs").write_text(production + "\n#[cfg(test)]\nmod c4_addition;\n")
        (adapter.parent / "mcp/c4_addition.rs").write_bytes((ROOT / "tools/contracts/fixtures/addition.rs").read_bytes())
        yield checkout, run
    finally:
        subprocess.run(["git", "worktree", "remove", "--force", str(checkout)], cwd=ROOT, check=True)


def reaches_every_surface(run, **env):
    run("cargo", "test", "-q", "--workspace", "--test", "mcp", "c4_one_declaration_reaches_every_surface", **env)
