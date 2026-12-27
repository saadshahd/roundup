"""C4: add only one declaration and one handler, then exercise production routers and MCP."""
import unittest

from probes import DECLARATIONS, ROOT, probed, reaches_every_surface


class Addition(unittest.TestCase):
    def test_c4_one_declaration_reaches_every_surface(self):
        with probed("addition") as (checkout, run):
            declaration = checkout / "crates/contracts/src/declarations.rs"
            original = declaration.read_text()
            declaration.write_text(original.replace("    todos_methods[\"todo\"] {\n", "    todos_methods[\"todo\"] {\n" + DECLARATIONS))
            run("just", "contracts")
            reaches_every_surface(run)
            caller = checkout / "packages/contracts/c4-addition.ts"
            caller.write_text('''import type { RpcMethods } from "./generated/methods";
import type { TodoId } from "./generated/todo/TodoId";
type Equal<A, B> = (<T>() => T extends A ? 1 : 2) extends (<T>() => T extends B ? 1 : 2) ? true : false;
type Assert<T extends true> = T;
export type C4Caller = Assert<Equal<RpcMethods["project.contractProbe"], {params: TodoId; result: TodoId}>>;
''')
            (checkout / "node_modules").symlink_to(ROOT / "node_modules", target_is_directory=True)
            run(str(ROOT / "node_modules/.bin/tsc"), "--project", "tsconfig.json")
            caller.unlink()
            # Without the declarations the generator writes what HEAD holds; `test_removal.py` runs the code of that state.
            declaration.write_text(original)
            run("just", "contracts")
            run("git", "add", "--intent-to-add", "packages/contracts/generated")
            run("git", "diff", "--exit-code", "HEAD", "--", "packages/contracts/generated")


if __name__ == "__main__":
    unittest.main()
